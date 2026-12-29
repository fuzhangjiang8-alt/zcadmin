// =============================================================================
// Vite 配置
//
// 关键点：
// 1. 开发环境用 proxy 把 /api 转发到后端，前端与后端同源 —— 这样 Cookie 能正常携带，
//    也绕开了 CORS 预检，开发体验最好。
// 2. 生产环境由 Nginx 或 axum 静态托管，同样保持同源。
// =============================================================================

import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';

// 本地启动测试脚本可用 VITE_API_TARGET 指向非默认后端端口；未设置时保持 127.0.0.1:8080。
// 不引入 Node 类型依赖，避免为配置读取环境变量新增 devDependency。
const backendTarget =
  (globalThis as { process?: { env?: Record<string, string | undefined> } }).process?.env?.VITE_API_TARGET
  || 'http://127.0.0.1:8080';

export default defineConfig({
  plugins: [vue()],

  server: {
    port: 5173,
    proxy: {
      // 所有 /api 请求转发到 Rust 后端
      '/api': {
        target: backendTarget,
        ws: true,
        changeOrigin: false,
        // 仅代理自身连接出错时返回网关状态，不覆盖后端真实的业务响应。
        configure(proxy) {
          proxy.on('error', (_error, _request, response) => {
            if (response && 'writeHead' in response && !response.headersSent && !response.writableEnded) {
              response.writeHead(502, { 'Content-Type': 'text/plain' }).end();
            }
          });
        },
      },
      // 健康检查也代理，便于本地排查
      '/healthz': backendTarget,
      '/readyz': backendTarget,
    },
  },

  build: {
    // 生产构建输出目录；后续会由 rust-embed 内嵌进单二进制
    outDir: 'dist',
    sourcemap: false,
    // 日期、时间轴等随实际入口拆分，全量指定 antd 会把低频组件拉回首屏。
    // 保留合理告警阈值（1100KB），避免真正出现异常膨胀时被掩盖。
    chunkSizeWarningLimit: 1100,
    rollupOptions: {
      output: {
        // Vue 与图标库单独缓存。
        // 业务代码改动时不需要重新下载组件库或图标包。
        manualChunks: {
          vue: ['vue', 'vue-router', 'vue-i18n', '@tanstack/vue-query'],
          icons: ['@ant-design/icons-vue'],
        },
      },
    },
  },
});
