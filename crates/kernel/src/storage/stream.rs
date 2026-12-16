//! 加密文件分批解密流：每批最多 8 个 64 KiB 块在受控阻塞池解密，
//! 经 `Body::from_stream` 有界产出，单连接内存恒定（≤ ~1 MiB），
//! 慢客户端断连时流被丢弃、后续批次不再执行。

use axum::body::{Body, Bytes};
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

struct State {
    file: Arc<Mutex<std::fs::File>>,
    key: String,
    dek: [u8; 32],
    prefix: [u8; 4],
    header_len: usize,
    file_len: u64,
    total_chunks: u64,
    next: u64,
    last: u64,
    skip_remaining: usize,
    remaining: u64,
}

/// 同步读取并解密 `[first, last]` 块（在阻塞池内执行）。
#[allow(clippy::too_many_arguments)]
fn read_batch(
    file: &Arc<Mutex<std::fs::File>>,
    key: &str,
    dek: [u8; 32],
    prefix: [u8; 4],
    header_len: usize,
    file_len: u64,
    total_chunks: u64,
    first: u64,
    last: u64,
) -> Result<Vec<u8>, String> {
    let header = crate::file_crypto::Header {
        dek,
        prefix,
        len: header_len,
    };
    let full = (crate::file_crypto::CHUNK + 16) as u64;
    let mut guard = file.lock().map_err(|_| "文件锁毒化".to_string())?;
    let mut out = Vec::with_capacity(((last - first + 1) as usize) * crate::file_crypto::CHUNK);
    for index in first..=last {
        let offset = header_len as u64 + index * full;
        guard
            .seek(SeekFrom::Start(offset))
            .map_err(|e| e.to_string())?;
        let ct_len = if index + 1 == total_chunks {
            file_len - offset
        } else {
            full
        };
        let mut ct = vec![0u8; ct_len as usize];
        guard.read_exact(&mut ct).map_err(|e| e.to_string())?;
        let chunk =
            crate::file_crypto::decrypt_chunk(&header, key, index, index + 1 == total_chunks, &ct)
                .map_err(|e| format!("{e}"))?;
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// 构造区间解密响应体（分批流式）。
#[allow(clippy::too_many_arguments)]
pub(super) fn decrypt_range_body(
    file: std::fs::File,
    header: &crate::file_crypto::Header,
    key: &str,
    file_len: u64,
    total_chunks: u64,
    first: u64,
    last: u64,
    out_len: u64,
    skip: usize,
) -> Body {
    let state = State {
        file: Arc::new(Mutex::new(file)),
        key: key.to_owned(),
        dek: header.dek,
        prefix: header.prefix,
        header_len: header.len,
        file_len,
        total_chunks,
        next: first,
        last,
        skip_remaining: skip,
        remaining: out_len,
    };
    let stream = futures_util::stream::unfold(state, |mut st| async move {
        if st.next > st.last {
            return None;
        }
        let batch_first = st.next;
        let batch_last = (st.next + 7).min(st.last);
        let (file, key, dek, prefix, header_len, file_len, total) = (
            st.file.clone(),
            st.key.clone(),
            st.dek,
            st.prefix,
            st.header_len,
            st.file_len,
            st.total_chunks,
        );
        let res = crate::blocking::run(move || {
            read_batch(
                &file,
                &key,
                dek,
                prefix,
                header_len,
                file_len,
                total,
                batch_first,
                batch_last,
            )
        })
        .await;
        st.next = batch_last + 1;
        let item = match res {
            Ok(Ok(mut bytes)) => {
                if st.skip_remaining > 0 && !bytes.is_empty() {
                    let cut = st.skip_remaining.min(bytes.len());
                    bytes.drain(..cut);
                    st.skip_remaining -= cut;
                }
                let keep = (st.remaining as usize).min(bytes.len());
                bytes.truncate(keep);
                st.remaining -= keep as u64;
                Ok(Bytes::from(bytes))
            }
            Ok(Err(msg)) => Err(std::io::Error::new(std::io::ErrorKind::InvalidData, msg)),
            Err(_) => Err(std::io::Error::other("解密调度失败")),
        };
        Some((item, st))
    });
    Body::from_stream(stream)
}
