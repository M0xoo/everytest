# On a real Android phone

Takes about 15 minutes. It needs Android 11 or newer, and on the computer the Android SDK, Java and `cargo build --release`.

1. How to undo it all in the end: turn Developer options off (its switch is at the top of that page), and set the screen lock back if you changed it.
2. On the phone: Settings > About phone, tap the build number seven times.
3. On the phone: Settings > System > Developer options > USB debugging on. On phones by Xiaomi also "Install via USB" and "USB debugging (Security settings)".
4. Connect it with a cable, unlock it, and tap Allow where it asks about debugging.
5. `adb devices` prints its serial number.
6. Leave it unlocked, and run `EVERYTEST_ANDROID_DEVICE=<serial number> node selftest/run.mjs android -- phone`.
7. While step 6 runs once more, pull the cable out. Two minutes later, plug it in and look: the app Address is gone, and animations and light or dark are as before.
8. The same over Wi-Fi: Developer options > Wireless debugging on, `adb pair` with the address and code it shows, and step 6 with the address and port in place of the serial number.

What changes on the phone while it runs: the app Address is installed, animations and dialogs about crashes are off, the screen stays on, and it switches to dark and turns. All of it is put back, which the tests check by comparing the settings, the list of apps and the ports before and after. That comparison stays on the computer. Your own apps, files and messages are not read or changed.
