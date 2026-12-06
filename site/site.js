// 复制按钮：复制同一块里 <code> 的文字，按钮上的字换成「已复制」两秒。
document.querySelectorAll(".copy").forEach((btn) => {
	const label = btn.textContent;
	btn.addEventListener("click", async () => {
		const text = btn.parentElement.querySelector("code").textContent.trim();
		try {
			await navigator.clipboard.writeText(text);
		} catch {
			const area = document.createElement("textarea");
			area.value = text;
			document.body.append(area);
			area.select();
			document.execCommand("copy");
			area.remove();
		}
		btn.textContent = btn.dataset.done;
		setTimeout(() => { btn.textContent = label; }, 2000);
	});
});

// 顶栏玻璃：先是 CSS 磨砂，浏览器空闲时再加载 glass.js（glisse，React 只在那里）换成真玻璃。
// 系统设了「减少透明效果」就不加载，顶栏是不透明底；加载失败只 warn，留着 CSS 磨砂。
const glass = document.querySelector(".top .glass[data-glass]");
if (glass && !matchMedia("(prefers-reduced-transparency: reduce)").matches) {
	const start = () => {
		import(new URL(glass.dataset.glass, document.baseURI).href)
			.then((m) => m.mount(glass))
			.catch((e) => console.warn("顶栏玻璃没加载上，保留 CSS 磨砂：", e));
	};
	if ("requestIdleCallback" in window) requestIdleCallback(start, { timeout: 3000 });
	else setTimeout(start, 1500);
}
