import { createApp } from "vue";

// Element Plus 基础变量先加载，随后由 element-overrides.css 覆盖为松绿主题。
import "element-plus/theme-chalk/base.css";
// 函数式调用的 ElMessage / ElMessageBox 需手动引样式（组件按需样式由 unplugin 注入）。
import "element-plus/es/components/message/style/css";
import "element-plus/es/components/message-box/style/css";

import "./styles/tokens.css";
import "./styles/element-overrides.css";
import "./styles/main.css";

import App from "./App.vue";

createApp(App).mount("#app");
