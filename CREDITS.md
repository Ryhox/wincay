# Credits

This project stands on other people's work. We list everyone whose code we use and everyone whose ideas taught us something. If you are missing or credited wrongly, please open an issue.

Licences and copyright lines were checked in each project's own licence file on 2026-12-27, except where marked.

## Code we use

| Project | Author | Licence | Where |
|---|---|---|---|
| [windows-rs](https://github.com/microsoft/windows-rs) | Microsoft Corporation | MIT or Apache-2.0 | Everything that talks to Windows |
| [serde](https://github.com/serde-rs/serde), [serde_json](https://github.com/serde-rs/json) | Erick Tryzelaar, David Tolnay | MIT or Apache-2.0 | Reading and writing the settings file |
| [itoa](https://github.com/dtolnay/itoa) | David Tolnay | MIT or Apache-2.0 | Used by serde_json |
| [zmij](https://github.com/dtolnay/zmij) | David Tolnay, after Victor Zverovich | MIT | Used by serde_json |
| [memchr](https://github.com/BurntSushi/memchr) | Andrew Gallant | MIT or Unlicense | Used by serde_json |

We use all of them under the MIT licence, whose text is at the end of this file.

The shape of the Claude logo comes from [Simple Icons](https://github.com/simple-icons/simple-icons) (CC0-1.0). Claude and its logo are trademarks of Anthropic. This project is not made, supported or approved by Anthropic.

## Ideas and lessons

We read these projects, their issues and their fixes, and wrote our own code.

| Project | Author | Licence | What it taught us |
|---|---|---|---|
| [FluentFlyout](https://github.com/unchihugo/FluentFlyout) | Hugo Li | GPL-3.0-or-later | Music player and flyouts that belong on Windows; the feature set we measure ourselves against; the player as a child window inside the taskbar |
| [PowerToys](https://github.com/microsoft/PowerToys) | Microsoft Corporation | MIT | Overlay windows that never take the focus |
| [Chromium](https://github.com/chromium/chromium) | The Chromium Authors | BSD-3-Clause (not checked by us) | Drawing into a child window that belongs to another process |
| [ManagedShell](https://github.com/cairoshell/ManagedShell), [Cairo Desktop](https://github.com/cairoshell/cairoshell) | Cairo contributors | Apache-2.0 | How a Windows shell replacement works, tray icons, window lists |
| [RetroBar](https://github.com/dremin/RetroBar) | dremin | Apache-2.0 | Taskbar replacement in daily use, and what breaks |
| [YASB](https://github.com/amnweb/yasb) | amnweb | MIT | Customizable bars on Windows |
| [WinRust](https://github.com/HuhDept/WinRust) | HuhDept | MIT or Apache-2.0 | A full taskbar and Start replacement on current Windows builds |
| [Seelen UI](https://github.com/eythaann/Seelen-UI) | eythaann | AGPL-3.0 | Per-widget styles, live settings, many hard-won fixes |
| [Zebar](https://github.com/glzr-io/zebar) | glzr.io | GPL-3.0 | Bar layout and configuration |
| [RoundedTB](https://github.com/RoundedTB/RoundedTB) | RoundedTB contributors | GPL-3.0 | Taskbar regions |
| [Windhawk mods](https://github.com/ramensoftware/windhawk-mods) | Ramen Software and the mod authors | varies, not checked | What people want to change most; the compositor overlay pattern of `mac-island-dock` |
| [CodexBar](https://github.com/steipete/CodexBar) | steipete | MIT | Ways to read the plan usage |
| [Claude Code Usage Monitor](https://github.com/Maciek-roboblog/Claude-Code-Usage-Monitor) | Maciek-roboblog | MIT | Showing plan usage while working |
| [usage-monitor-for-claude](https://github.com/jens-duttke/usage-monitor-for-claude) | jens-duttke | MIT | Plan usage in the Windows tray, and how often to ask |
| [Usage4Claude](https://github.com/f-is-h/Usage4Claude) | f-is-h | MIT | Session and week at a glance |
| [reopen](https://github.com/pizza-p4rkr/reopen) | p4rkr | MIT | System-wide Ctrl+Shift+T |
| [PersistentWindows](https://github.com/kangyu-california/PersistentWindows) | kangyu-california | GPL-3.0 | Restoring window positions across monitors |
| [ExplorerTabUtility](https://github.com/w4po/ExplorerTabUtility) | w4po | MIT | Working with Explorer tabs |
| [MicaWPF](https://github.com/Simnico99/MicaWPF) | Simnico99 | MIT | How native Windows 11 materials are applied |
| [Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons) | Microsoft Corporation | MIT | Planned icon set |

- **FlashFill** by Sumit Gulwani (2011) and later programming-by-example research at Microsoft: the basis for Tab-complete.
- **zsh-autosuggestions** and Kali Linux: suggestions in the terminal.
- **Hyprland** and other Linux desktops: Super+drag, scratchpad, separate springs for movement.
- **Apple**: hot corners, and the fluid-interface talks our motion rules are based on.
- Everyone who reported a bug in the projects above.

## MIT licence

For windows-rs (Copyright (c) Microsoft Corporation), memchr (Copyright (c) 2015 Andrew Gallant), serde, serde_json, itoa and zmij (no copyright line in their licence files):

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
