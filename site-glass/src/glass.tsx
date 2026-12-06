// 官网顶栏的玻璃板：官网其余部分是静态 HTML，这里是唯一用 React 的地方。
// site.js 在浏览器空闲时动态 import 打包好的 site/glass.js，再调 mount。
// 玻璃来自 glisse（MIT，https://github.com/0kzh/glisse）：Chrome 里扭曲背后的页面，Safari、Firefox 里是磨砂加高光边。
// glisse 运行时往 <head> 插自己的 <style>，所以产物只有一个 JS。
/*! glisse 1.0.2 | MIT License | Copyright (c) 2026 Kelvin Zhang | https://github.com/0kzh/glisse */
import { createRoot } from "react-dom/client";
import { Glass } from "glisse";

/** 在 host 里渲染一块铺满它的玻璃，渲染后给 host 加上 is-glass 类（CSS 看到这个类就撤掉 CSS 磨砂）。 */
export function mount(host: HTMLElement): void {
	createRoot(host).render(
		<Glass variant="regular" style={{ width: "100%", height: "100%", borderRadius: "inherit", pointerEvents: "none" }} />,
	);
	host.classList.add("is-glass");
}
