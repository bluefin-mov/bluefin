Bluefin Remote for Chrome and Chromium
=====================================

Use this preview on the computer you want to share. You need one active
display and a desktop browser that permits local extensions and Native
Messaging. The browser captures the screen. Rust handles approved input.
You do not need a developer toolchain, a gateway or a paid service.

Only use a trusted copy. These previews have no verified publisher. The Mac
build is ad hoc signed and is not notarized. If the browser, your organization
or the OS blocks setup, leave protections enabled and use view only.

Set up the sharing computer
---------------------------

1. Extract the whole ZIP to a permanent, private folder that only you can
   change. Keep it in place. Open a terminal in the extracted folder that
   contains this file. Run as your normal user, without elevation.

2. Register for one browser. For Chrome on Linux or macOS run

       ./bluefin-remote register chrome

   On Windows use PowerShell in the extracted folder and run

       .\bluefin-remote.exe register chrome

   For Chromium replace chrome with chromium. If a Linux ZIP extractor lost
   the executable bits, restore those two file permissions with

       chmod u+x bluefin-remote bluefin-remote-host

3. Open chrome://extensions in that browser. If permitted, enable Developer
   mode, choose Load unpacked and select the top-level extension folder next
   to this file. Confirm that the Bluefin Remote extension ID is

       jdchbbamjeagdfobblpbcnpfapoicmbg

   Stop if it differs. Reload https://bluefin.mov/ in a normal browser tab.
   Only the top-level Bluefin home page can connect. The localhost player,
   other sites and embedded pages cannot start the helper.

Linux input requires local X11 with XTest, XKB and RandR 1.5. Wayland and
multiple displays are unsupported in this browser setup. macOS requires
screen recording access for the browser and Accessibility permission for
bluefin-remote-host. Windows application privilege limits apply. The setup
tool cannot change OS permissions. Sandboxed browsers and custom profile
directories may prevent Native Messaging.

Share and stop
--------------

Unlock Bluefin on both devices with the same personal passkey. Under More
or Settings, open Remote and link the devices through Bluefin Connect if
needed. Select the sharing computer on the viewer. Verify the device name.
Connecting to Bluefin and allowing desktop input are separate decisions.

On the sharing computer, check Allow keyboard and mouse, choose your entire
display in the browser picker and approve the local prompt only if you
intend to grant control. A tab or window cannot grant input. On the viewer,
choose Take control. Stay present. A viewer can operate other applications,
change settings or delete files with your privileges. Switching applications
does not stop sharing. Stop before opening sensitive material.

Where Host this desktop is available, you can instead choose the display
and approve locally before the viewer connects. While hosting, linked devices
with your personal passkey can reconnect without another local prompt.
Keep Bluefin open and unlocked. Stop hosting to end that approval.

Escape on the viewer releases held input. To end access, stop sharing using
the browser's sharing indicator or stop hosting in Bluefin. A disconnected
viewer may be able to reconnect during an approved hosting period. Check
that the capture indicator has gone away before leaving the computer.

Check, remove or update
-----------------------

Replace register in step 2 with status to check the package files and
current-user registration. Also check that the extension is enabled in the
browser. Status cannot verify capture, passkey support or OS permissions.

To uninstall, stop sharing, remove the extension from chrome://extensions
and repeat step 2 with remove instead of register. Repeat for each browser
you registered. Revoke any separate OS permission you granted. You can now
delete the folder. Remove the old version before installing a new one.
If a different registration exists, use the original folder and its removal
instructions. Setup will not overwrite it.

See BUILD.txt, LICENSE.txt, notices/ and source/ for the build and licenses.
