# Zima Link for iPhone and iPad

Pair your iPhone or iPad with your computers (Zima Desktop) and Android phones (Zima launcher), then send files and
the clipboard both ways, end-to-end encrypted. It runs the same Rust Link code as the desktop
([`crates/zima-link`](../crates/zima-link)), so every Zima device speaks the same protocol.

- **iOS 13 and later.**
- **Pairing**: on the computer, Settings › Devices › *Show a pairing code*; on the iPhone, pick the computer under
  *Nearby*, type the code, *Pair* (or the other way round). If the devices cannot see each other, use *Pair by
  address*. A paired device stays paired until you remove it: nothing expires.
- **Sending**: *Send files* or *Send clipboard* next to a paired device.
- **Receiving**: keep Zima Link open (iOS pauses apps in the background). Text goes on the clipboard; files appear in
  *Received files* and in the Files app: On My iPhone › Zima Link › Zima.
- iOS asks once to allow Zima Link on the local network: it is needed to find your computers.

## Build

GitHub Actions builds it on every change (*iOS (Zima Link)* workflow): Rust tests, the Rust library for iPhone and
the simulator, then the app for both, and an **unsigned** `ZimaLink-unsigned.ipa` artifact. Apple only lets signed
apps run on an iPhone: sign the `.ipa` with your Apple ID using a sideloading tool, or build from Xcode with your
own team. App Store distribution needs a paid Apple developer account.

On a Mac (Xcode, Rust, [XcodeGen](https://github.com/yonaskolb/XcodeGen)):

```bash
./build-rust.sh
```

```bash
xcodegen
```

```bash
open ZimaLink.xcodeproj
```
