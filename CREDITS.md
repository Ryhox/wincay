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
| [indexmap, equivalent](https://github.com/indexmap-rs), [hashbrown](https://github.com/rust-lang/hashbrown) | their contributors | MIT or Apache-2.0 | Used by serde_json |
| [foldhash](https://github.com/orlp/foldhash) | Orson Peters | Zlib | Used by hashbrown |
| [rustc-demangle](https://github.com/rust-lang/rustc-demangle) | Alex Crichton | MIT or Apache-2.0 | Names of functions in the problem log |
| [jsQR](https://github.com/cozmo/jsQR) | Cozmo and Cosmo Wolfe | Apache-2.0 | Reading the QR code in the app for phones (`crates/phone/app/scan.js`). We made it smaller and left out its table for Japanese characters |
| [dcsctp](https://github.com/webrtc/dcsctp) | The WebRTC project authors | Apache-2.0 | Channels of the direct way between a phone and this PC |
| [dimpl](https://github.com/algesten/dimpl), [str0m-wincrypto and str0m-proto](https://github.com/algesten/str0m) | Martin Algesten and contributors | MIT or Apache-2.0 | Its encryption (DTLS), with Windows' own cryptography |
| [arrayvec](https://github.com/bluss/arrayvec), [bytes](https://github.com/tokio-rs/bytes), [cfg-if](https://github.com/rust-lang/cfg-if), [deranged, num-conv, powerfmt](https://github.com/jhpratt), [fastrand](https://github.com/smol-rs/fastrand), [getrandom, rand, rand_core](https://github.com/rust-random), [log](https://github.com/rust-lang/log), [nom](https://github.com/rust-bakery/nom), [once_cell](https://github.com/matklad/once_cell), [base64ct, chacha20, cpufeatures](https://github.com/RustCrypto), [thiserror](https://github.com/dtolnay/thiserror), [time, time-core](https://github.com/time-rs/time) | their contributors | MIT, most of them also Apache-2.0 | Used by these |
| [subtle](https://github.com/dalek-cryptography/subtle) | Isis Agora Lovecruft, Henry de Valence | BSD-3-Clause | Used by dimpl |
| [qrcodegen](https://github.com/nayuki/QR-Code-generator) | Project Nayuki | MIT | The code that connects a phone |

We use all of them under the MIT licence, whose text is at the end of this file, except foldhash, which only exists under the Zlib licence, subtle (BSD-3-Clause), and jsQR and dcsctp (Apache-2.0).

The setup is made with [Inno Setup](https://jrsoftware.org/isinfo.php) by Jordan Russell and Martijn Laan (Inno Setup License).

The shape of the Claude logo comes from [Simple Icons](https://github.com/simple-icons/simple-icons) (CC0-1.0). Claude and its logo are trademarks of Anthropic. This project is not made, supported or approved by Anthropic.

## Art

| What | Artist | Licence | What we changed |
|---|---|---|---|
| [Hibiscus rosa-sinensis](https://commons.wikimedia.org/wiki/File:Hibiscus_rosa-sinensis_BYN.jpg), the flower in the logo, in the icon of the programs and at the top of the README | [Megustanlasframbuesas](https://commons.wikimedia.org/wiki/Special:ListFiles/Megustanlasframbuesas) | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) | Coloured, the flower cut out, and two of its leaves turned, made smaller and placed behind it. No line was redrawn |
| [Highway light trains at night](https://commons.wikimedia.org/wiki/File:Highway_light_trains_at_night_(Unsplash).jpg), the album cover of the example song | Jamie Street | CC0-1.0 | Cut square and made small |
| [Colorful beach huts on beach](https://commons.wikimedia.org/wiki/File:Colorful_beach_huts_on_beach_(Unsplash).jpg), the photo of the example download | Arno Smit | CC0-1.0 | Cut square and made small |
| [Young Serif](https://github.com/noirblancrouge/YoungSerif), the letters of the name at the top of the README | Bastien Sozeau | OFL-1.1 | Nothing |

`logo.png`, `name-light.png` and `name-dark.png` in `docs/pictures`, the icon of the programs (`crates/stamp/wincay.ico`) and the icons of the app for phones (`crates/phone/app/icon-192.png`, `crates/phone/app/icon-512.png`, `crates/phone/app/icon-round.png`) contain the flower, so they are under CC BY-SA 4.0 as well, not under the GPL.

## Ideas and lessons

We read these projects, their issues and their fixes, and wrote our own code.

| Project | Author | Licence | What it taught us |
|---|---|---|---|
| [FluentFlyout](https://github.com/unchihugo/FluentFlyout) | Hugo Li | GPL-3.0-or-later | Music player and flyouts that belong on Windows; the feature set we measure ourselves against; the player as a child window inside the taskbar |
| [PowerToys](https://github.com/microsoft/PowerToys) | Microsoft Corporation | MIT | Overlay windows that never take the focus; starting at sign-in through a task instead of the normal autostart list; what to check before an update is used |
| [Chromium](https://github.com/chromium/chromium) | The Chromium Authors | BSD-3-Clause (not checked by us) | Drawing into a child window that belongs to another process |
| [Android](https://android.googlesource.com/platform/frameworks/base) | The Android Open Source Project | Apache-2.0 (not checked by us) | Which card comes first: playing before paused, and nothing moves while somebody looks |
| [ManagedShell](https://github.com/cairoshell/ManagedShell), [Cairo Desktop](https://github.com/cairoshell/cairoshell) | Cairo contributors | Apache-2.0 | How a Windows shell replacement works, tray icons, window lists |
| [RetroBar](https://github.com/dremin/RetroBar) | dremin | Apache-2.0 | Taskbar replacement in daily use, and what breaks |
| [YASB](https://github.com/amnweb/yasb) | amnweb | MIT | Customizable bars on Windows |
| [WinRust](https://github.com/HuhDept/WinRust) | HuhDept | MIT or Apache-2.0 | A full taskbar and Start replacement on current Windows builds |
| [Seelen UI](https://github.com/eythaann/Seelen-UI) | eythaann | AGPL-3.0 | Per-widget styles, live settings, many hard-won fixes |
| [Zebar](https://github.com/glzr-io/zebar) | glzr.io | GPL-3.0 | Bar layout and configuration |
| [RoundedTB](https://github.com/RoundedTB/RoundedTB) | RoundedTB contributors | GPL-3.0 | Taskbar regions |
| [Windhawk mods](https://github.com/ramensoftware/windhawk-mods) | Ramen Software and the mod authors | varies, not checked | What people want to change most; the compositor overlay pattern of `mac-island-dock` |
| [Tauri](https://github.com/tauri-apps/tauri) | Tauri Programme within The Commons Conservancy | MIT or Apache-2.0 | Signing the version of an update together with its files |
| [rustup](https://github.com/rust-lang/rustup) | The Rust Project | MIT or Apache-2.0 | How a running program replaces itself |
| [libp2p](https://github.com/libp2p/specs) | The libp2p contributors | not checked by us | "WebRTC Direct": how a web page reaches a program without a server in between |
| [liquid-glass-studio](https://github.com/iyinchao/liquid-glass-studio) | iyinchao | MIT | How glass bends what lies behind its edge, for the page on the phone |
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
- **Apple**: hot corners, the fluid-interface talks our motion rules are based on, and the Dynamic Island, where news opens for a moment and goes back.
- **Apple** again: AirDrop and Liquid Glass, whose look the page on the phone follows. We use none of Apple's code or pictures.
- **Samsung**: the Now Bar, a stack of cards that is switched by swiping up or down.
- Everyone who reported a bug in the projects above.

## MIT licence

For windows-rs (Copyright (c) Microsoft Corporation), arrayvec (Copyright (c) Ulrik Sverdrup "bluss" 2015-2023), base64ct (Copyright (c) 2014 Steve "Sc00bz" Thomas, Copyright (c) 2021-2025 The RustCrypto Project Developers), chacha20 and cpufeatures (Copyright (c) 2019-2026 The RustCrypto Project Developers), bytes (Copyright (c) 2018 Carl Lerche), cfg-if (Copyright (c) 2014 Alex Crichton), deranged, num-conv, powerfmt and time (Copyright (c) 2023-2024 Jacob Pratt et al.), dimpl and str0m (Copyright 2022 Martin Algesten), fastrand, once_cell and thiserror (no names given), getrandom, log and rand (Copyright (c) 2014 The Rust Project Developers, Copyright (c) 2018-2026 The rust-random Project Developers), nom (Copyright (c) 2014-2019 Geoffroy Couprie), memchr (Copyright (c) 2015 Andrew Gallant), rustc-demangle (Copyright (c) 2014 Alex Crichton), indexmap (Copyright (c) 2016--2017), equivalent (Copyright (c) 2016--2023), hashbrown (Copyright (c) 2016 Amanieu d'Antras), qrcodegen (Copyright (c) Project Nayuki), serde, serde_json, itoa and zmij (no copyright line in their licence files):

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## BSD licence, 3 clauses

For subtle.

> Copyright (c) 2016-2017 Isis Agora Lovecruft, Henry de Valence. All rights reserved.
> Copyright (c) 2016-2024 Isis Agora Lovecruft. All rights reserved.
>
> Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:
>
> 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
>
> 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.
>
> 3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.
>
> THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

## Apache licence 2.0

For jsQR and dcsctp.

```
                                 Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS

   APPENDIX: How to apply the Apache License to your work.

      To apply the Apache License to your work, attach the following
      boilerplate notice, with the fields enclosed by brackets "{}"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.

   Copyright {yyyy} {name of copyright owner}

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.
```
