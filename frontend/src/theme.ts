// =============================================================================
// Ant Design Vue 主题令牌
//
// 职责：把品牌色、圆角、字体等"会影响所有组件"的取值集中到一处。
// 边界：只放 antd 设计令牌；布局类样式仍写在各组件 scoped style 里，
//       CSS 变量见 styles.css（两者取值保持同源）。
//
// 为什么要它：之前只在 styles.css 里用 CSS 覆盖了几个组件的主色，
//   按钮是靛蓝、链接/复选框/标签页仍是 antd 默认蓝 #1677ff，
//   同屏出现两种蓝紫是最显脏的地方。改这里一次，全库组件统一。
// =============================================================================

export const theme = {
  token: {
    // 品牌色：靛蓝 600。500 太亮、白底上像超链接色，600 更沉稳。
    colorPrimary: '#4f46e5',
    colorInfo: '#4f46e5',
    // 语义色往"去荧光"方向收一档，避免默认的高饱和绿/红刺眼
    colorSuccess: '#16a34a',
    colorWarning: '#d97706',
    colorError: '#dc2626',
    // 正文与背景基色：略偏冷的近黑，纯 #000 会显得生硬
    colorTextBase: '#1b2230',
    colorBgBase: '#ffffff',
    borderRadius: 8,
    fontSize: 14,
    fontFamily:
      "-apple-system, BlinkMacSystemFont, 'Segoe UI', 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', sans-serif",
  },
};
