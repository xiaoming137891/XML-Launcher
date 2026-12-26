# 自定义 UI / 外观主题说明

自定义主题默认关闭，此时界面以蓝白为基调，随 Windows 深色偏好切换。已保存的主题和图标会在启动时自动恢复。

这里的「外观主题」指启动器界面配色与背景，与「更多 → 皮肤与披风」页的玩家皮肤是两套独立功能。

## 导航与辅助偏好

「设置 → 个性化 → 主页和导航」可隐藏下载、联机、更多入口，保留启动和设置。展开「侧栏分类」还能单独控制 10 个分类。点「显示全部入口」后保存，可恢复导航并保留公告。从快捷方式临时进入隐藏页时，当前导航仍会显示。可在此处保存本地公告，或使用允许跨域、无需登录、无重定向的 HTTPS 纯文本地址（UTF-8，最多 16 KB）。填写地址后，每次进入主页都会向该站点请求文本，站点可以看到连接的网络地址。不会携带 Cookie。失败时可点「重新加载」，有本地文字则先显示它。

主页文字和入口保存在 PCLLauncherData/home.json。请点「保存主页和导航」应用。它们独立于主题模板，不随重置外观而清除。恢复时点「填入默认值」再保存。

在「设置 → 个性化」选择新主题可以切换配色，保留背景图、图标和字体。点「撤销切换」回到上一次配色。界面密度和液态玻璃独立保存，切换主题不会改动这两项。

液态玻璃默认关闭。开启时才加载本地控件，应用于主导航、首页工具栏和简短确认框。列表与内容卡片保留实底。关闭开关后会卸载玻璃控件。系统减少透明度、增强对比度、强制颜色或字号超过 16 px 时暂用普通控件，保留开关偏好。减少动态效果会降低动画幅度。显卡性能有限时建议关闭液态玻璃。经典磨砂配色可以独立使用。

主导航可拖动选中项，也可以用方向键切换。开关支持拖动和空格操作。确认框支持 Esc 取消，取消后焦点回到原按钮。

## 1. 入口

`设置 → 个性化`。

页面提供：

- 主题模板包含云杉林、赤陶峡谷、海晶石、樱花谷、末地城、青金矿，每套都有浅色和深色
- 界面密度可选紧凑、标准（默认）、宽松
- 磨砂玻璃系列：纯净白玻璃、深空黑玻璃、冰蓝玻璃、紫晶玻璃、极简透明玻璃
- 纯色面板系列：纯白、深灰、冰蓝、紫调、纯黑
- 跟随系统 / 手动浅色 / 手动深色
- 纯色背景：直接选择背景颜色，不再只能导入图片
- 全局背景图与 4 种填充模式（铺满、适应、拉伸、平铺）
- 文字样式：文字颜色、次要文字颜色、字体、字号、字重，并支持按背景亮度自动匹配深色/浅色文字
- 小 UI 样式：侧边栏 / 设置选项卡文字颜色、说明颜色、选中颜色、主题主色、导航项背景浓度
- 自定义标题栏标志、导航图标、6 个设置选项卡图标和主按钮图标，也可以逐个恢复
- 简易画板，可把画作应用为头像或装饰图标
- 外观模板保存 / 应用 / 删除（最多 12 个）
- 一键「恢复默认配色」与「重置外观」

## 2. 文件结构

```text
static/theme/theme.css        # 独立外观样式，只在 html[data-ui-enabled="true"] 下生效
static/theme/theme.js         # 主题计算、持久化、图标与背景控制，暴露 window.XiaomingTheme
src/routes/settings/appearance.svelte   # 自定义 UI 设置页
src-tauri/src/commands/ui.rs  # ui-theme.json 的读取 / 保存 / 删除
```

`src/app.html` 在 `<head>` 中加载这两个静态资源：

```html
<link rel="stylesheet" href="%sveltekit.assets%/theme/theme.css" />
<script defer src="%sveltekit.assets%/theme/theme.js"></script>
```

自定义图标通过 `data-icon-slot` 与对应的按钮关联。主题主要调整以下 CSS 变量和少量面板样式。

```text
--bg / --bg-deep / --card / --card-hover / --border
--primary / --primary-dim / --text / --text-dim
```

## 3. 切换方式

`theme.js` 在 `<html>` 上写入数据属性：

| 属性 | 取值 | 说明 |
|---|---|---|
| `data-density` | `compact` / `standard` / `comfortable` | 界面密度 |
| `data-liquid-glass` | `true` / `false` | 液态玻璃偏好 |
| `data-ui-enabled` | `true` | 外观主题总开关 |
| `data-ui-category` | `glass` / `solid` | 当前系列 |
| `data-ui-mode` | `light` / `dark` | 当前解析后的明暗 |
| `data-ui-fill` | `cover` / `contain` / `stretch` / `tile` | 背景填充模式 |
| `data-ui-fallback` | `solid` | 浏览器不支持 backdrop-filter 时自动降级 |
| `data-ui-icon-slots` | 空格分隔的槽位名 | 已设置的自定义图标 |

具体颜色、透明度、模糊强度和背景图由 `theme.js` 计算后写入 `--ui-*` 行内变量。

## 4. 配置存储

配置文件：

```text
PCLLauncherData/ui-theme.json
```

Tauri 命令：

- `load_ui_theme`
- `save_ui_theme`
- `reset_ui_theme`

前端优先写入该 JSON 文件，同时缓存到 `localStorage`，用于启动时快速恢复、减少闪烁。启动器会在启动时读取已保存的主题。

配置内容包括：

```json
{
  "enabled": false,
  "density": "standard",
  "liquidGlass": false,
  "category": "glass",
  "preset": "deep-space",
  "mode": "system",
  "background": {
    "image": "",
    "fill": "cover",
    "color": "",
    "customColor": false
  },
  "glass": { "blur": 24, "opacity": 0.58, "tint": "#050912", "tintOpacity": 0.24, "border": 0.18 },
  "solid": { "base": "", "customBase": false, "opacity": 1, "border": 0.12 },
  "typography": {
    "textColor": "",
    "dimColor": "",
    "fontFamily": "",
    "fontSize": 14,
    "fontWeight": 400
  },
  "navigation": {
    "textColor": "",
    "dimColor": "",
    "activeColor": "",
    "accentColor": "",
    "itemBg": 0
  },
  "icons": {},
  "templates": []
}
```

空字符串表示「跟随当前预设」，所以切换预设时仍会自动获得合适的默认配色。`background.color` 是纯色背景，也是图片加载前的底色；`customColor=false` 时使用预设背景色。

## 5. 降级策略

启动时检测：

```js
CSS.supports('backdrop-filter', 'blur(2px)') ||
CSS.supports('-webkit-backdrop-filter', 'blur(2px)')
```

不支持时：

- `<html>` 写入 `data-ui-fallback="solid"`；
- `theme.css` 关闭所有模糊；
- 配色切换为同一预设对应的纯色面板。

纯色面板系列本身不使用模糊，因此不受该检测影响。

## 6. 图片读取与隐私

- 只通过用户点击「选择背景图片 / 选择图标」触发 `<input type="file">` 读取；
- 不扫描磁盘、不监听文件夹、不上传图片；
- 「自动匹配背景」只会读取已经导入到内存中的背景图片，用于估算平均亮度；
- 启动时如果发现旧配置已有背景图、但从未设置过文字颜色，会自动按图片亮度补一次深色/浅色文字，避免升级后看不清；
- 背景图最大 12 MB，图标最大 4 MB；
- 背景自动压缩到最长边 1920、JPEG 0.86；图标压缩到最长边 512、保留 PNG 透明通道；
- 图片以 data URL 形式存入本地配置，不会发送到网络。

## 7. 模板

模板保存在同一份 `ui-theme.json` 的 `templates` 数组内，保存当前的系列、预设、明暗、背景、颜色参数与图标。模板不包含模板列表本身，数量上限 12，避免配置无限膨胀。

## 8. 注意事项

- 「恢复默认配色」只关闭外观主题，不会删除已保存的配置、背景或图标；再次选择预设即可恢复。
- 「重置外观」会清除背景、图标和模板，恢复标准密度，关闭液态玻璃，并删除 `ui-theme.json`。
- 自定义图标按功能绑定。原有的 `side1` 至 `side8` 依次对应启动、下载、版本选择、版本设置、联机、日志与帮助、皮肤与披风、设置。位置变化不会让图标错位。
- 外观主题只改外观，不会绕过开发者验证，也不会影响 P2P 总开关。
