# On a real iPhone or iPad

Takes about 15 minutes. It needs iOS 17 or newer, and a Mac with Xcode and `cargo build --release`.

1. How to undo it all in the end: turn Developer Mode off, set Auto-Lock and light or dark back, and in Xcode > Window > Devices and Simulators right-click the phone and choose Unpair.
2. On the Mac: Xcode > Settings > Accounts has your Apple account.
3. Connect the phone with a cable, unlock it, tap Trust and enter its passcode.
4. On the phone: Settings > Privacy & Security > Developer Mode on. It starts again; confirm there.
5. On the phone: Settings > Display & Brightness: Light, and Auto-Lock to Never. Leave it unlocked.
6. Run `selftest/ios/real/check.sh "<name of the phone>"`. If the Mac asks to use the key for signing, allow it; if the phone asks for its passcode, enter it.
7. Only with a free Apple account, if it says that the phone does not trust the developer: Settings > General > VPN & Device Management, tap your account, Trust, and step 6 again.
8. Pull the cable out, leave both in the same Wi-Fi, and do step 6 again.

What changes on the phone while it runs: the apps Shopping and EveryTest-Runner are there, and it switches to dark and turns. Both apps are gone in the end, and the script looks for them. Nothing else on the phone is read, except a picture and a video of the screen, which stay on the Mac and are deleted.

What changes in your Apple account: Xcode registers the phone and the names of the two apps there. A paid account can remove them at developer.apple.com > Certificates, Identifiers & Profiles; a phone counts towards the limit of the year until then.
