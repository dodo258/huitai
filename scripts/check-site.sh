#!/bin/sh
# 官网检查：sh scripts/check-site.sh（.agentq/verify 最后一步，不联网，几秒跑完）
# 1. HTML 里引用的 style.css、site.js、glass.js、img/*.png 都盖了当前内容的版本号；
# 2. 首屏脚本 site.js 不超过 2048 字节（glisse 只能动态加载）；
# 3. 打包好的 glass.js 里没有本机路径；
# 4. 中英两页各有且只有一个顶栏玻璃（data-glass）；
# 5. 装了 site-glass 的依赖时，glass.js 和当前源码重新构建出来的一致。
set -u

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
site="$root/site"
pages="index.html en/index.html"
fail=0
bad() {
	echo "check-site: $*" >&2
	fail=1
}

cd "$site" || exit 1

for f in style.css site.js glass.js img/*.png; do
	if [ ! -r "$f" ]; then
		bad "读不到 site/$f"
		continue
	fi
	v=$(shasum -a 256 "$f" | cut -c1-8)
	for html in $pages; do
		grep -qF "$f?v=$v\"" "$html" || bad "site/$html 里 $f 没盖新版本号（应为 ?v=${v}），跑 scripts/stamp-site.sh"
	done
done

size=$(wc -c <site.js | tr -d ' ')
[ "$size" -le 2048 ] || bad "site/site.js 有 $size 字节，超过 2048：首屏脚本不能变大，大的东西放进 site-glass 动态加载"

for p in /Users/ "$HOME" "$root"; do
	[ -n "$p" ] || continue
	if grep -qF "$p" glass.js; then
		bad "site/glass.js 里有本机路径 ${p}，查 site-glass 的构建参数"
	fi
done

for html in $pages; do
	n=$(grep -o 'data-glass=' "$html" | wc -l | tr -d ' ')
	[ "$n" = 1 ] || bad "site/$html 里有 $n 个 data-glass=，应该正好 1 个（顶栏那块玻璃）"
done

if [ -d "$root/site-glass/node_modules" ] && command -v npm >/dev/null 2>&1; then
	tmp=$(mktemp -d) || exit 1
	trap 'rm -rf "$tmp"' EXIT
	# 构建参数只在 site-glass/package.json 里写一份；后面的 --outfile 覆盖它的输出位置。
	if ! npm --prefix "$root/site-glass" run build --silent -- --log-level=warning --outfile="$tmp/glass.js"; then
		bad "site-glass 构建失败，看上面 esbuild 的报错"
	elif ! cmp -s "$tmp/glass.js" glass.js; then
		bad "site/glass.js 不是当前源码构建的，跑 npm --prefix site-glass run build 和 scripts/stamp-site.sh"
	fi
else
	echo "check-site: 跳过：没装 site-glass 依赖或没有 npm（npm --prefix site-glass ci 后才比对 glass.js 和源码）"
fi

[ "$fail" = 0 ] && echo "check-site: 通过"
exit "$fail"
