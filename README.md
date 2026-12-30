<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/name-dark.png">
    <img src="docs/pictures/name-light.png" width="440" alt="Wincay">
  </picture>
</p>

<p align="center">Windows QoL (. ❛ ᴗ ❛.)</p>

<p align="center"><img src="docs/pictures/overview.png" width="760" alt="The settings of Wincay, with a switch for each card: music, Claude, timer and downloads"></p>

Wincay adds useful features to the Windows 11 desktop without replacing the things that already work.

Right now, it adds small cards to the normal taskbar. One shows your currently playing music and lets you control playback. Another brings Claude Code closer to your desktop: you can see what it is doing, check your plan usage and respond to requests without searching for the terminal. There is also a timer, a card for your downloads, and one that sends files to your phone and back. You only switch on the ones you want, and switch between them with the mouse wheel.

The cards can follow the Windows 11 look or use Wincay's own style. Their appearance and behaviour can be changed in one settings app.

Wincay is still at an early stage. The taskbar cards are the starting point for a larger project: bringing useful Windows improvements, customisation and features from other applications together in one place. The aim is to make everyday use of Windows more comfortable without making it heavier or getting in the way of existing features.

## Get it

Download `Wincay-Setup.exe` from the [latest release](https://github.com/Ryhox/wincay/releases/latest) and open it. After that, Wincay keeps itself up to date.

Windows will probably show a warning, because it does not know Wincay yet and I do not have a certificate for it. Click "More info" and then "Run anyway". If Smart App Control is switched on, Windows can block Wincay completely.

## Safety and privacy

Wincay does not modify Windows system files or need an account. It works without administrator rights; only the phone card asks for them once, to open Windows' firewall for it. It does not collect personal data. When you close it, the normal Windows taskbar remains as it was.

It goes online to look for a new version here on GitHub after every start, and you can switch that off. An update is only installed if it is signed with my key. GitHub builds every release from the code you see here, which you can check with `gh attestation verify Wincay-Setup.exe --repo Ryhox/wincay`.

The Claude Code card uses the Claude Code installation on your PC to retrieve usage information. Enabling it adds a few lines to Claude Code's settings; disabling it removes them again. The downloads card sees which new files appear and which program writes them. It only opens pictures, to show a small preview.

The phone card only works inside your own network, and no file goes through the internet. You scan a code and your phone opens wincay.ryhox.dev, so you install nothing on it. If you like, you can add that page as an app. Only the page comes from the internet, your files go straight from one device to the other. In some browsers they are not encrypted on their way, so use it at home and not in a café.

Wincay does not inject DLLs or modify game memory. However, it has not been tested or approved by anti-cheat providers, so compatibility with every game cannot be guaranteed.

## Licence

Wincay is free and open source under [GPL-3.0-or-later](LICENSE). There is no warranty; see the licence for details.

The project also builds on ideas and work from other developers. See [CREDITS.md](CREDITS.md) for acknowledgements. The flower is [drawn by Megustanlasframbuesas](https://commons.wikimedia.org/wiki/File:Hibiscus_rosa-sinensis_BYN.jpg) and painted by me! ([CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/))

Claude is a trademark of Anthropic. Wincay is an independent project and is not affiliated with or endorsed by Anthropic.
