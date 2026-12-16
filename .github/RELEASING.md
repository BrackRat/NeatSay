# 发版流程

发版分成两段：

- **构建**：不带任何机密，谁都能跑，fork 也一样。
- **签名并发布到 dl.neatsay.app**：只有仓库所有者在 GitHub 上批准后才会执行。

| Workflow | 触发 | 机密 | 结果 |
| --- | --- | --- | --- |
| `build.yml` | push 到 main、PR（含 fork）、手动 | 无 | Actions artifacts `neatsay-windows-x64` / `neatsay-macos-arm64` / `neatsay-macos-x64`（保留 30 天） |
| `release.yml` | 推送 `v*` tag（fork 中跳过） | 只在 `publish` job 中，经 `production` 环境审批后才提供 | R2 上的新版本 + GitHub Release |

`release.yml` 的执行顺序：

1. `build`：调用 `build.yml`。tag 必须与版本号一致；发版构建不读缓存，也不跑测试（测试已在 main 上跑过）。
2. `attest`：给安装包生成构建来源证明。只在公开仓库中运行。
3. `publish`：先停在 `production` 环境等待审批。批准后依次执行：
   - 校验产物的 sha256；
   - `node scripts/release.mjs sign`：签名 `releases.json`。这一步只用到 Node 内置模块，不执行 `pnpm install`；
   - 用 runner 自带的 AWS CLI 上传到 R2：先传更新包，最后传 `releases.json`；
   - 确认线上的 `latest` 已经是新版本。
4. `github-release`：用同一个安装包和对应的 `changelog/<ver>.md` 创建 GitHub Release。

## 每次发版

```powershell
pnpm release prepare        # 在 main 上：按提交推算版本号，写 changelog/<ver>.md 草稿
```

把 `changelog/<ver>.md` 改写成面向用户的中文：小节只能是 `## 新增` / `## 改进` / `## 修复`，然后删除 `<!-- draft -->` 标记。

```powershell
pnpm release tag --dry-run  # 只做检查
```

```powershell
pnpm release tag            # 提交发版文件，打 v<ver> tag，推送 main 和 tag
```

之后在 GitHub → Actions → Release 中查看这次运行。build 完成后，先下载 artifact 自测一遍，再点 **Review deployments → production → Approve**。不批准的话，这个版本永远不会推送给用户。

`pnpm release:publish`（本地构建、签名、上传）保留作应急通道。两条路径互斥：版本一旦上线，另一条路径的检查就会拒绝再次发布。

## 一次性设置（仓库所有者）

1. **`production` 环境**：Settings → Environments → New environment `production`。
   - Required reviewers：只添加自己。保持 “Prevent self-review” **关闭**，否则自己推的 tag 无法由自己批准。
   - Deployment branches and tags：选 Selected，只加 tag 规则 `v*`。
   - 私有仓库的 Required reviewers 需要 GitHub Pro 或 Team。仓库公开后免费可用。
   - **必须先建好环境，再推第一个 tag。** 否则 GitHub 会自动创建一个没有保护的同名环境。不过那时机密还不存在，签名步骤会失败，什么也不会发布。
2. **环境机密**：放在 `production` 环境里，不要放在仓库级 secrets 中。
   - `NEATSAY_SIGNING_KEY`：Ed25519 私钥的 PEM 全文，与 1Password 中 “NeatSay PrivateKey” 的内容相同。
   - `R2_ACCESS_KEY_ID` / `R2_SECRET_ACCESS_KEY`：在 Cloudflare → R2 → Manage API tokens 中创建。权限选 **Object Read & Write**，范围**只限 `neatsay-releases` 这个 bucket**。
   - `R2_ACCOUNT_ID`：Cloudflare 账号 ID。
3. **tag 保护**：Settings → Rules → Rulesets → New tag ruleset。
   - Target 填 `v*`；
   - 开启 Restrict creations / updates / deletions；
   - Bypass list 只加自己（Repository admin）。
4. **main 分支保护**：开启 Require a pull request，Bypass 只加自己。
5. **fork PR 审批**：Settings → Actions → General → “Require approval for all outside collaborators”。

## 隔离设计

- 机密只存在于 `production` 环境中，只有在审批之后、并且由 `v*` tag 触发的 `publish` job 才能拿到。仓库级没有任何机密。
- `build.yml` 没有机密，权限只有 `contents: read`。fork 和 PR 拿到的 `GITHUB_TOKEN` 是只读的，也拿不到环境机密。仓库中没有使用 `pull_request_target`。
- `release.yml` 带有 `if: github.repository == 'BrackRat/NeatSay'`，在 fork 中直接跳过。fork 构建出的包没有我们的签名，无法推送给已安装的用户。
- 所有第三方 action 都用 commit SHA 固定版本。checkout 时不保留凭据（`persist-credentials: false`）。
- R2 凭据只对一个 bucket 有读写权限。签名私钥丢失或泄露时的处理方法，见 CLAUDE.md 中 “Versions and releases” 一节。
