# 皮肤系统说明

点击启动页头像或进入“更多 → 皮肤与披风”即可打开 `/skin`。

## 1. 目录规范

对齐 PCL2 的皮肤目录：

```text
.minecraft/
└── PCL/
    ├── Skins/        # 本地皮肤（64×64 / 64×32 PNG）
    └── Capes/        # 本地披风（64×32 / 22×17 PNG）

PCLLauncherData/
├── skin-state.json   # 离线账号与本地皮肤/披风的绑定关系
└── skin_cache/       # 微软正版皮肤缓存，不修改官方资源
```

导入时会校验 PNG 文件头、尺寸并完整解码一次；损坏或尺寸不符的文件会被拒绝。
皮肤库重命名/删除时会同步更新离线账号的绑定。

## 2. 3D 预览

`src/lib/SkinPreview.svelte` 使用现有 Three.js 渲染器，接入开源 skinview3d 角色模型和 skinview-utils 纹理处理：

- 透明背景 WebGL 渲染器，兼容全局磨砂玻璃面板；
- 64×64 双层皮肤显示帽子、外套、袖子、裤腿覆盖层。旧 64×32 皮肤转换后仍可预览；
- 本地皮肤默认自动识别手臂模型，可手动选 Steve 粗手臂或 Alex 细手臂。旧版皮肤默认按 Steve 显示。
- 「立体外层」使用 Bucciafico 的像素立体化算法，仅为主预览生成有厚度的帽子、外套、袖口和裤腿。没有可用外层时仍能查看普通皮肤。
- 如果 64×64 皮肤没有透明像素而花纹消失，可开启「保留原始外层」。如看到背景色挡住了脸或衣服，关闭此项。两个外层选项只影响预览，均不改写原始皮肤。
- 披风背面面板预览；
- 默认使用类似官方启动器的正视视角，鼠标拖拽旋转、滚轮缩放；自动旋转默认关闭；
- 动态导入 Three.js，只在皮肤页加载，不增加启动器主页负担；
- 组件销毁时释放 WebGL 上下文、几何体、材质与纹理。

皮肤库按可见范围生成缩略图，复用一个离屏渲染器和有限缓存。离开页面时停止队列并释放纹理与渲染资源。

## 2.1 官方默认皮肤库

`list_default_skins` 从本机已安装的 Minecraft 客户端 jar 的
`assets/minecraft/textures/entity/player/{wide,slim}` 读取官方默认皮肤：

- Steve、Alex、Zuri、Sunny、Noor、Makena、Kai、Efe、Ari；
- 本机存在客户端 jar 时优先使用其中的完整默认皮肤库。
- 没有客户端时，使用 PCL 的 Steve 贴图预览粗手臂和细手臂模型。

库卡片提供：

- 使用：正版账号调用微软官方皮肤接口上传；离线账号保存到本地并绑定；
- 复制：保存一份副本到本地皮肤库；
- 细纤皮肤：使用 slim 贴图和细手臂上传/绑定；
- 添加新皮肤：导入本地 64×64 / 64×32 PNG；
- 添加到皮肤库：把当前预览（包括正版当前皮肤）保存到本地库。

## 3. 当前账号头像

主页和账号设置使用 `AccountAvatar.svelte`：从当前皮肤 PNG 裁剪头部
正面 (8,8,8,8) 和帽子覆盖层 (40,8,8,8)，不再使用字母占位。

- 离线账号：读取 `skin-state.json` 中绑定的本地皮肤；
- 微软正版账号：读取 `skin_cache` 中的官方皮肤缓存；缓存不存在时请求
  Minecraft 官方 profile 接口并下载纹理；
- 没有皮肤时使用本地生成的默认皮肤头像，不需要联网。

## 4. 应用到账号

### 离线账号

`apply_skin` 只保存本地绑定：

```json
{
  "accounts": {
    "offline-xxx": {
      "skin": "my-skin.png",
      "model": "classic",
      "cape": "my-cape.png"
    }
  }
}
```

启动器头像、皮肤预览会立即使用该皮肤。原版离线游戏本身不会把皮肤
同步给其他玩家；如需在游戏内显示，需要使用客户端皮肤 Mod/服务器支持。

### 微软正版账号

使用账号登录时保存的 Minecraft access token，调用官方接口：

```text
POST https://api.minecraftservices.com/minecraft/profile/skins
```

- `variant=classic|slim`，`file` 为当前 PNG；
- 成功后重新读取官方 profile 并更新 `skin_cache`；
- 不会篡改任何官方资源，也不会修改本地 accounts.json 中的令牌；
- 令牌过期时返回“请重新登录微软账号”，不会静默失败；
- 官方接口限制约每分钟一次，频繁上传会提示稍后再试。

披风：Mojang 不提供自定义披风上传。导入的本地披风只用于启动器内预览
和离线账号绑定；正版账号的披风由官方管理，不会被覆盖。

## 5. 缓存刷新

「刷新皮肤缓存」会重新读取正版 profile（离线账号则重新读取本地绑定），
并在头像更新后广播 `skin-updated` 事件，让主页和账号列表头像同步刷新。

## 6. 命令列表

| 命令 | 说明 |
|---|---|
| `list_skins` / `list_capes` | 列出本地皮肤/披风，含缩略图 data URL |
| `read_skin` / `read_cape` | 读取单个文件 |
| `import_skin` / `import_cape` | 导入并校验 PNG |
| `save_skin_data` | 保存前端生成的随机皮肤 |
| `delete_skin` / `delete_cape` | 删除并清理账号绑定 |
| `rename_skin` | 重命名并同步绑定 |
| `get_account_skin` | 读取当前账号皮肤（离线本地 / 正版官方缓存） |
| `refresh_skin_cache` | 强制刷新正版皮肤缓存 |
| `apply_skin` | 从本地皮肤库绑定离线账号或上传正版皮肤 |
| `apply_skin_data` | 直接使用皮肤数据；正版账号不上传副本到本地库 |
| `list_default_skins` | 从本机客户端 jar 读取官方默认皮肤 |
