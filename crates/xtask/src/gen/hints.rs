//! `xtask gen` 生成后的挂载提示输出（从 `gen/mod` 拆出，控制单文件行数）。

/// 打印把生成实体接入插件 `lib.rs` 所需的挂载步骤。
pub(super) fn print_mount_hints(plugin: &str, table: &str) {
    println!("\n还需要两步（在 plugins/{}/src/lib.rs）：", plugin);
    println!("  1) 顶部加: mod {}; 与 mod {}_types;", table, table);
    println!("  2) router() 里加: .merge({}::router())", table);
    println!(
        "  3) 把 {}::list/detail/create/update/delete 加进插件的 OpenAPI paths",
        table
    );
    println!(
        "  4) 在插件 permissions() 里声明：{}:{}:list / add / edit / delete",
        plugin, table
    );
}
