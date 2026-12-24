# Security

LightTravel gives an AI a mouse and a keyboard. So a hole in it matters, and reports are very welcome.

## Report a hole in private

Please do not open a public issue for it. Use
[Report a vulnerability](https://github.com/Pedrowtst/LightTravel/security/advisories/new) instead: only the
people who maintain LightTravel can read that. Say what an attacker could do, and how you did it. This is a
small project without paid staff, so please allow some days for an answer.

These are the promises that count. If you can break one of them, it is a hole:

- No AI can press **Allow** through LightTravel, or change what you have allowed.
- An AI gets no picture of a window that it was not told to work in, apart from the whole screen when it asks for that openly.
- It cannot use a terminal or the Run box, or type into the Start menu. It opens nothing whose name says that it is
  a script or a program file.
- A small program that an AI writes for a reflex sees and uses one window only. It presses no key that its card did
  not name, and has no way to files, to the internet or to other programs.
- Nothing is clicked or typed after you have stopped it, or while the bar is gone.
- No other user of this computer can use the line between AI apps and LightTravel.
- An update is only installed when it is exactly the file that belongs to the release.

These limits are known:

- A program that already runs under your name can do whatever you can do. LightTravel cannot protect you from it.
- Risky buttons are recognised by their words, in English and Portuguese. It can miss one.
- A name does not always say that something is a program. Windows hides the .exe at the end of a file name, and a browser
  only says "Open file". Such a click can start a program.
- Text on a website or in a mail may try to give an AI orders. LightTravel warns the AI, and no AI is safe from it.

Only the newest version gets repairs. LightTravel offers it to you by itself.

## Is this download real?

LightTravel is only given out at https://github.com/Pedrowtst/LightTravel/releases. GitHub builds every release from
the source you see here and signs a proof of that. The proof stands in a public record with the date and the name
of this repository, and nobody can change it later. With [GitHub's own tool](https://cli.github.com) you can check it:

```
gh attestation verify LightTravel-Windows.zip --repo Pedrowtst/LightTravel
```

Without that tool, compare the fingerprint of your download with the one at `sha256` in
[latest.json](https://github.com/Pedrowtst/LightTravel/releases/latest/download/latest.json):

```
certutil -hashfile LightTravel-Windows.zip SHA256
```

The download is not signed with a certificate for Windows yet. That is why Windows warns you about it.
