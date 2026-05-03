# Gaben's Sharpie Usage Guide

[**中文**](#中文) **|** [**English**](#english)

---

## 中文

### 使用说明

本文档聚焦于 `Gaben's Sharpie` 的日常使用流程与安全操作顺序，帮助你在编辑 Steam 元数据时降低错配风险。

### 关键警告（务必先看）

在准备应用本地配置前，请严格按以下顺序操作：

1. 先执行 **从Steam加载**（从 Steam `appinfo.vdf` 重新加载到内存）
2. 再执行 **从本地加载**（将本地快照覆盖到当前内存）

原因：本地快照按 `app_id` 对应写入。如果当前内存中的数据不是最新 Steam 状态，可能出现应用条目变化后映射错位，导致 `appinfo` 内容错误的风险。

### 安全操作最短清单

- 启动工具后先点一次 `从Steam加载`
- 如需套用本地快照，再点 `从本地加载`
- 检查列表和详情是否对应正确应用
- 最后再 `保存到Steam` 写回 Steam

### 标准工作流

1. 启动程序
   - 可直接运行

2. 筛选与定位应用
   - 使用搜索框按名称过滤
   - 使用分类切换：全部 / 程序 / DLC

3. 编辑元数据
   - 右侧表单支持实时编辑（名称、开发商、发行商、日期等）
   - 表单变化会立即写入内存并标记为已修改

4. 保存与撤销
   - `保存到Steam`: 写回 `appinfo.vdf` 并新建 `.bak` 备份
   - `撤销修改`: 从 `.bak` 恢复，撤销写回后的结果

### 配置与数据文件

- `config/base.toml`: 窗口大小、位置、布局等 UI 配置
- `config/steam.toml`: 本地快照文件（`Save Local` / `Load Local`）
- `%LOCALAPPDATA%\GabenSharpie\modifications.json`: 内存修改缓存
- `appinfo.vdf.bak`: 写回前自动生成的备份文件

### 常见问题排查

- `Load Local` 后列表异常：先 `Reload` 再 `Load Local`，检查是否恢复正常
- 保存失败：确认 Steam 未占用文件、路径可写、磁盘空间正常
- 日期未生效：使用 `YYYY-MM-DD` 格式，例如 `2026-05-04`

---

## English

### Usage Guide

This document focuses on practical and safe usage of `Gaben's Sharpie`, especially the correct operation order when applying local snapshots.

### Critical Warning (Read First)

Before applying local configuration data, always use this order:

1. Run **Reload** first (load current Steam `appinfo.vdf` into memory)
2. Run **Load Local** second (apply your local snapshot onto that in-memory state)

Why: local snapshot entries are matched by `app_id`. If your in-memory state is stale, app list changes can cause mismatches, so edits may be applied to unintended entries.

### Minimal Safe Checklist

- Click `Load from Steam` once after startup
- If needed, click `Load from local` after reload
- Verify list/form mapping on several key apps
- Click `Save to Steam` only after verification

### Standard Workflow

1. Start the app

2. Find target apps
   - Filter by search text
   - Switch categories: All / Program / DLC

3. Edit metadata
   - The right-side form updates in memory immediately
   - Modified rows are marked as changed

4. Save or undo
   - `Save to Steam`: write changes back to `appinfo.vdf`
   - `Undo Modifications`: restore from `.bak`

### Config and Data Files

- `config/base.toml`: window and UI layout settings
- `config/steam.toml`: local snapshot file
- `%LOCALAPPDATA%\GabenSharpie\modifications.json`: pending in-memory modification cache
- `appinfo.vdf.bak`: backup generated before save

### Troubleshooting

- Strange list after `Load Local`: run `Reload` then `Load Local` again
- Save failed: ensure Steam is not locking the file and path is writable
- Date not applied: use `YYYY-MM-DD`, for example `2026-05-04`

