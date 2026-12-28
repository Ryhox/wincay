# Wincay » Windows QoL (. ❛ ᴗ ❛.)

<p align="center">
  <img width="2048" alt="Wincay" src="https://github.com/user-attachments/assets/8f1cbd7c-7425-4907-abb1-f3a256b1af61" />
</p>


Wincay adds useful features to the Windows 11 desktop without replacing the things that already work.

Right now, it adds two small cards to the left side of the normal taskbar. One shows your currently playing music and lets you control playback. The other brings Claude Code closer to your desktop: you can see what it is doing, check your plan usage and respond to requests without searching for the terminal. Switch between the cards with the mouse wheel.

Both cards can follow the Windows 11 look or use Wincay's own style. Their appearance and behaviour can be changed in one settings app.

<p align="center">
  <img src="docs/pictures/overview.png" alt="Wincay settings, showing the music and Claude Code cards" />
</p>

Wincay is still at an early stage. The taskbar cards are the starting point for a larger project: bringing useful Windows improvements, customisation and features from other applications together in one place. The aim is to make everyday use of Windows more comfortable without making it heavier or getting in the way of existing features.

## Safety and privacy

Wincay does not modify Windows system files, require administrator rights or need an account. It does not collect personal data. When you close it, the normal Windows taskbar remains as it was.

Wincay does not make network requests on its own. The Claude Code card uses the Claude Code installation on your PC to retrieve usage information. Enabling it adds a few lines to Claude Code's settings; disabling it removes them again.

Wincay does not inject DLLs, modify game memory or simulate mouse and keyboard input. However, it has not been tested or approved by anti-cheat providers, so compatibility with every game cannot be guaranteed.

## Licence

Wincay is free and open source under [GPL-3.0-or-later](LICENSE). There is no warranty; see the licence for details.

The project also builds on ideas and work from other developers. See [CREDITS.md](CREDITS.md) for acknowledgements.

Claude is a trademark of Anthropic. Wincay is an independent project and is not affiliated with or endorsed by Anthropic.
