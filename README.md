# Indigo Desktop for Linux

A Linux native client for [Indigo Domotics](https://www.indigodomo.com/).

The goal is a full-featured Linux client with the familiar layout of Indigo’s Mac app. Support for more devices and more of the Mac client’s features will grow over time.

![A dimmer selected in the device list with its controls below](screenshots/devices.png)

## Features

- **Devices** — Browse by folder, room, or level. Search by name, tag, or ID with **Ctrl+F**. Filter by device type, then use **On** or **Off** to narrow the list to lights and switches.
- **Overview** — Turn lights and switches on or off, adjust brightness, or choose a color on RGB lights. Select **Relay** to find compatible plugin devices such as Auto Lights zones. Turning a zone off pauses its automation.
- **States** — Search all the state names and values Indigo reports for a device. **Copy all** copies the full list, including plugin states.
- **Edit** — Enable or disable a supported device, or add and remove existing Indigo tags. Tag changes take effect immediately and can move a device to another room. Sensors are read-only.
- **Automations** — Enable or disable schedules, check triggers and variables, and run action groups with confirmation. Use the Mac client to rename devices or change how an automation works.
- **Event Log** — Events from the same second share a date and time heading, just like in the Mac client. Times use the Indigo server’s clock and show AM or PM. Search by message, source, or time and copy text directly from the log. Pause the display or show only warnings and errors. The log follows new entries until you scroll up or select text. Scroll back to the bottom or choose **Latest** to catch up. The app keeps up to 500 entries in memory.
- **Sources** — Choose **Only** to follow one plugin or built-in source. Choose **Hide** to leave out noisy sources. **Reset** brings them all back.
- **Mini log** — Open a small window from the Event Log while you work elsewhere. It remembers hidden sources on this computer. The full log keeps its own filters.
- **Quick Controls** — On Omarchy, use the house icon to control lights and switches and check sensors. Click the pushpin beside a device to pin it on this computer. Your pins appear in both the desktop app and the bar.

![Searchable name and value columns in the States tab](screenshots/states.png)

![Evening events grouped by date and time in the Event Log](screenshots/event-log.png)

Use **Hide sidebar** for more room to read long messages. **Show sidebar** brings the navigation back.

![Mini Log with one source hidden](screenshots/mini-log.png)

## Install

1. Download the [release](https://github.com/mlamoure/indigo-desktop-linux/releases) for your computer. Choose **AMD64 (x86_64)** for most Intel and AMD PCs or **ARM64 (aarch64)** for 64-bit ARM systems.
2. Extract the archive. Open a terminal in the extracted folder and run `./scripts/install`. The app installs for your user account.
3. On Omarchy, enable **Settings → General → Show Indigo in the menu bar** for Quick Controls. Your desktop session needs `~/.local/bin` on its PATH.

You’ll need Indigo 2026.1 or later and a Linux desktop with an unlocked keyring. The settings window uses GTK 4, Python with PyGObject, and the libsecret tools.

## Connect to Indigo

Click **⚙ Settings** in the upper-right corner of any view or press **Ctrl+,** (Control and comma). On Omarchy, you can also open **Settings** from the house icon in the bar.

In **Settings → Connection**, enter your HTTPS Reflector address or a secure direct address such as `https://indigo.example.org:8176`. Create a dedicated API key in [Indigo Account → Authorizations](https://www.indigodomo.com/account/authorizations), paste it into **API key**, and choose **Save**. The key stays in your desktop keyring.

### General settings

Open **Settings → General** and choose how Indigo runs on this computer. Click **Save** to apply your changes.

- **Show Indigo in the menu bar** adds the house icon for Quick Controls. Turn it off to hide the icon. This option appears on Omarchy.
- **Stay connected in the background** is on by default. After you open the desktop or Quick Controls, Indigo keeps receiving device updates and log entries even when you close both. With this off, the app disconnects after one minute.
- **Start automatically at login** opens the desktop window when you sign in to Linux. This works independently of the background connection.

![The three switches in General settings on Omarchy](screenshots/general.png)

### Organize rooms

Open **Settings → Room map**. Drag a tag from **Available tags** onto a level, or select it and click the level name. Drag a room to another level to move it. Drag it back to **Available tags** to remove the assignment. Choose **Save** to update the desktop and Quick Controls.

Search by room name or tag. If a tag is missing, type its exact name and press **Enter**. Use **Add level** to create a destination. Tags like `room-kitchen` and `level-main` also work automatically. The map stays on this computer and leaves your Indigo tags and folders unchanged.

![Drag rooms between levels in the Room map settings](screenshots/room-map.png)

Devices with just a level appear under **Other**. Check **Review** for missing or conflicting tags.

### Missing a device or control?

Check **Remote Display** in Indigo. The desktop shows the devices Indigo shares with remote clients. Controls depend on the device type and the capabilities Indigo reports. Some devices are read-only. Quick Controls shows a smaller list of supported lights, switches, and sensors.

Indigo Desktop for Linux is an independent project and is not affiliated with Indigo Domotics.
