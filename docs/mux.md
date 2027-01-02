# Mux

| Name | Value |
| --- | --- |
| Mux identity | Placement belongs to the running server session, independent of GUI IDs and connection route names; a restarted server starts fresh |

## Remote panes in local layouts

| Name | Value |
| --- | --- |
| `tls_clients[].local_pane_layout` | `false`; set `true` on the mux that owns the displayed split tree |
| `unix_domains[].local_pane_layout` | `false`; same, e.g. with `proxy_command = { "ssh", "-T", HOST, "dot-term", "cli", "proxy" }` |
| `unix_domains[].proxy_command` | Client-only; `dot-term-mux-server` neither listens on it nor exports it as `WEZTERM_UNIX_SOCKET` |
| `ssh_domains[].local_pane_layout` | `false`; same, `multiplexing = "WezTerm"` only |
| Attachment | Fresh remote shells; existing remote tabs/windows are not imported, only adopted |
| Ownership | Local tabs and splits; each remote shell has an independent backing tab in the remote's `__backing:<host>` workspace |
| Hidden workspaces | `__detached`, `__backing:*`|
| Replace | `dot-term cli replace-pane --pane-id ID --domain-name DOMAIN [--wait-for-ready]`; same slot, fresh shell |
| Relayed commands | Program, directory and explicitly set variables travel; the remote supplies the rest of the environment, as with SSH domains |
| Split | `dot-term cli split-pane --pane-id ID`; stays in the pane's domain |
| Adopt | `dot-term cli adopt-pane --domain-name DOMAIN --remote-pane-id ID [--window-id ID]`; moves the backing tab to `__backing:<host>` |
| Adoptable | `dot-term cli adopt-pane --domain-name DOMAIN --list`; not shown by any route, not relayed, not another host's backing tab |
| Lua capability | `wezterm.mux.supports_local_pane_layout`; `wezterm.mux.local_pane_layout_domains` = `{ "tls", "unix", "ssh" }` |
| Client-pane metadata | `pane:get_metadata().remote_pane_id`; ID on the immediately connected mux |
| Reattachment | Live TLS reconnects retain panes unless the server restarted; unix/SSH disconnects close their panes; the next attach adopts orphaned `__backing:<host>` tabs into `__detached` |

## Clipboard

| Name | Value |
| --- | --- |
| Paste | Programs read the clipboard with an OSC 52 query (`OSC 52 ; c ; ?`), in local and remote panes alike |
| Reader | The GUI or iOS app typed at last; only dot-term clients are asked |
| Allowed | The pane being typed into, in the focused window; any other query gets an empty reply at once |
| Relays | `GetClipboard` is pushed hop by hop; the reply returns as pane input |
| Scripts | `dot-term copy` takes standard input, `dot-term paste` prints; both go through the terminal, so they need one |
| Neovim | `vim.g.clipboard = "osc52"` |
