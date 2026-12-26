import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.Commons as Commons
import qs.Ui

BarWidget {
  id: root

  moduleName: "indigo.desktop"
  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  readonly property bool demo: Quickshell.env("INDIGO_DESKTOP_DEMO") === "1"
  property bool showing: false
  property bool online: false
  property string status: "Connecting to Indigo…"
  property var devices: []
  property string roomKey: ""
  property string roomName: "All rooms"
  property bool pinnedOnly: false
  property string category: "All"

  readonly property color panelText: "#e9edf5"
  readonly property color muted: "#a8b6cc"
  readonly property color divider: "#384155"
  readonly property color selection: "#354967"
  readonly property color amber: "#edc888"
  readonly property color mint: "#9addcb"

  function key(item) {
    return JSON.stringify([item.level, item.room])
  }

  readonly property var roomEntries: {
    const levels = new Map()
    for (const device of devices) {
      if (!levels.has(device.level))
        levels.set(device.level, new Set())
      levels.get(device.level).add(device.room)
    }
    const entries = []
    for (const level of Array.from(levels.keys()).sort()) {
      entries.push({heading: true, label: level || "Unassigned"})
      for (const room of Array.from(levels.get(level)).sort())
        entries.push({heading: false, label: room || "Other", key: JSON.stringify([level, room])})
    }
    return entries
  }

  readonly property var filtered: {
    const query = search.text.trim().toLowerCase()
    return devices.filter(item =>
      (!pinnedOnly || item.pinned) &&
      (!roomKey || key(item) === roomKey) &&
      (category === "All" || item.category === category) &&
      (!query || [item.name, item.room, item.level, item.value].join(" ").toLowerCase().includes(query)))
  }
  readonly property var controls: filtered.filter(item => item.category !== "Sensor")
  readonly property var sensors: filtered.filter(item => item.category === "Sensor")

  function selectRoom(key, name, pinned) {
    roomKey = key
    roomName = name
    pinnedOnly = pinned
    inventory.contentY = 0
  }

  function acceptSnapshot(line) {
    try {
      const snapshot = JSON.parse(line)
      const nextDevices = snapshot.items.filter(item => item.kind === "Device" &&
        (item.category === "Sensor" ||
         (item.controllable && (item.category === "Light" || item.category === "Switch"))))
      if (JSON.stringify(nextDevices) !== JSON.stringify(devices)) {
        devices = nextDevices
        if (roomKey && !devices.some(item => key(item) === roomKey))
          selectRoom("", "All rooms", false)
      }
      online = snapshot.online
      status = online ? (demo ? "●  Demo connected" : "●  Indigo connected") :
        (snapshot.status || "Offline · Last known values")
    } catch (error) {
      online = false
      status = "Indigo bridge returned an invalid snapshot"
    }
  }

  function send(command) {
    if (online && bridge.running)
      bridge.write(JSON.stringify(command) + "\n")
  }

  function close() {
    showing = false
    reconnect.stop()
    bridge.running = false
    online = false
  }

  readonly property bool opened: showing
  function open() {
    if (!showing) toggle()
  }

  function activeWidget() {
    const widgets = bar && typeof bar.moduleWidgets === "function" ? bar.moduleWidgets(moduleName) : [root]
    return widgets.find(widget => widget && widget.opened) || null
  }

  function geometry() {
    return JSON.stringify({screen: popup.popupScreen.name, left: popup.anchor.rect.x,
      top: popup.anchor.rect.y, width: popup.contentWidth, height: popup.contentHeight,
      barHeight: popup.anchorWindow.height})
  }

  function toggle() {
    if (showing) {
      close()
      return
    }
    showing = true
    status = "Connecting to Indigo…"
    bridge.running = true
    search.forceActiveFocus()
  }

  IpcHandler {
    target: "indigo.desktop"
    function toggle(): void {
      const chosen = root.activeWidget() || (root.bar && typeof root.bar.findPanelWidget === "function"
        ? root.bar.findPanelWidget(root.moduleName) : null)
      ;(chosen || root).toggle()
    }
    function close(): void { root.broadcast("close") }
    function geometry(): string {
      const visible = root.activeWidget()
      return visible ? visible.geometry() : "closed"
    }
    function status(): string {
      const visible = root.activeWidget()
      return visible ? visible.status : "closed"
    }
  }

  Process {
    id: bridge
    command: root.demo ? ["indigo-desktop", "--bridge", "--demo"] : ["indigo-desktop", "--bridge"]
    stdinEnabled: true
    stdout: SplitParser { onRead: data => root.acceptSnapshot(data) }
    onExited: {
      root.online = false
      if (root.showing) {
        root.status = root.devices.length ? "Offline · Last known values" : "Indigo bridge exited"
        reconnect.restart()
      }
    }
  }

  Timer {
    id: reconnect
    interval: 3000
    onTriggered: if (root.showing) bridge.running = true
  }

  WidgetButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    text: "󰋜"
    tooltipText: "Indigo"
    onPressed: root.toggle()
  }

  component Label: Text {
    textFormat: Text.PlainText
    font.family: Commons.Style.font.family
    font.pixelSize: Commons.Style.font.body
    color: root.panelText
    elide: Text.ElideRight
  }

  component Heading: Label {
    font.pixelSize: Commons.Style.space(10)
    font.letterSpacing: 1.2
    font.bold: true
    color: root.muted
  }

  component Button: Controls.Button {
    id: control
    property bool selected: false
    property bool leftAligned: false
    property color highlight: root.selection
    property color selectedText: "#bfdbff"
    implicitHeight: Commons.Style.space(30)
    leftPadding: Commons.Style.space(8)
    rightPadding: Commons.Style.space(8)
    hoverEnabled: true
    opacity: enabled ? 1 : 0.55
    contentItem: Label {
      text: control.text
      verticalAlignment: Text.AlignVCenter
      horizontalAlignment: control.leftAligned ? Text.AlignLeft : Text.AlignHCenter
      color: control.selected ? control.selectedText : root.panelText
    }
    background: Rectangle {
      radius: Commons.Style.space(7)
      color: control.selected ? control.highlight : (control.hovered ? "#30394a" : "transparent")
      border.color: "#92caff"
      border.width: control.visualFocus ? 1 : 0
    }
  }

  component PinButton: Button {
    id: pin
    required property var deviceItem
    enabled: root.online
    Accessible.name: (deviceItem.pinned ? "Unpin " : "Pin ") + deviceItem.name
    onClicked: root.send({op: "pin", id: deviceItem.id})

    contentItem: Item {
      implicitWidth: icon.width
      implicitHeight: icon.height

      Canvas {
        id: icon
        anchors.centerIn: parent
        width: Commons.Style.space(16)
        height: width
        readonly property bool filled: !!pin.deviceItem.pinned
        readonly property color ink: filled ? root.amber : root.muted
        onFilledChanged: requestPaint()
        onInkChanged: requestPaint()
        onPaint: {
          const pen = getContext("2d")
          pen.reset()
          pen.scale(width / 16, height / 16)
          pen.strokeStyle = ink
          pen.fillStyle = ink
          pen.lineWidth = 1.4
          pen.beginPath()
          pen.moveTo(4.5, 2.5)
          for (const [x, y] of [[11.5, 2.5], [10.5, 4.5], [10.5, 7], [12.5, 9],
                                [12.5, 10.5], [3.5, 10.5], [3.5, 9], [5.5, 7], [5.5, 4.5]])
            pen.lineTo(x, y)
          pen.closePath()
          if (filled)
            pen.fill()
          else
            pen.stroke()
          pen.beginPath()
          pen.moveTo(8, 10.5)
          pen.lineTo(8, 14.5)
          pen.stroke()
        }
      }
    }
  }

  // A parked top bar can be a single pixel high. Its icon extends above
  // the visible output. Anchor to the bottom edge of that surface instead.
  Item {
    id: popupOrigin
    readonly property var surface: root.QsWindow.window
    width: root.width
    height: root.height
    y: {
      if (!surface || !root.bar || root.bar.position !== "top" || surface.height >= root.height)
        return 0
      const bottom = root.mapToItem(surface.contentItem, 0, root.height).y
      return Math.max(0, surface.height - bottom) + root.barSize
    }
  }

  PopupCard {
    id: popup
    anchorItem: popupOrigin
    // A one-pixel bar sits just outside the desktop. Vertical sliding can
    // put the top of its popup on the adjacent strip instead of the desktop.
    anchor.adjustment: popupOrigin.surface && popupOrigin.surface.height === 1 && root.bar.position === "top"
      ? PopupAdjustment.SlideX : PopupAdjustment.Slide
    bar: root.bar
    owner: root
    open: root.showing
    contentWidth: fittedContentWidth(Commons.Style.space(550))
    contentHeight: fittedContentHeight(Commons.Style.space(485))

    Rectangle {
      anchors.fill: parent
      color: "#1c222e"
      radius: Commons.Style.space(12)
      Keys.priority: Keys.BeforeItem
      Keys.onEscapePressed: root.close()

      ColumnLayout {
        anchors.fill: parent
        spacing: 0

        RowLayout {
          Layout.fillWidth: true
          Layout.fillHeight: true
          spacing: 0

          Controls.ScrollView {
            Layout.preferredWidth: Math.max(105, Math.round(parent.width * 0.28))
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            Layout.preferredHeight: 0
            clip: true
            contentWidth: availableWidth

            Column {
              width: parent.width
              spacing: Commons.Style.space(3)
              padding: Commons.Style.space(8)

              Button {
                width: parent.width - parent.padding * 2
                text: "All rooms"
                leftAligned: true
                selected: !root.roomKey && !root.pinnedOnly
                onClicked: root.selectRoom("", text, false)
              }
              Button {
                width: parent.width - parent.padding * 2
                text: "Pinned"
                leftAligned: true
                selected: root.pinnedOnly
                onClicked: root.selectRoom("", text, true)
              }
              Repeater {
                model: root.roomEntries
                delegate: Loader {
                  id: entry
                  required property var modelData
                  width: parent.width - parent.padding * 2
                  sourceComponent: modelData.heading ? floorHeading : roomButton

                  Component {
                    id: floorHeading
                    Heading {
                      width: entry.width
                      topPadding: Commons.Style.space(10)
                      leftPadding: Commons.Style.space(8)
                      text: entry.modelData.label.toUpperCase()
                    }
                  }

                  Component {
                    id: roomButton
                    Button {
                      width: entry.width
                      text: entry.modelData.label
                      leftAligned: true
                      selected: root.roomKey === entry.modelData.key
                      onClicked: root.selectRoom(entry.modelData.key, text, false)
                    }
                  }
                }
              }
            }
          }

          Rectangle {
            Layout.fillHeight: true
            implicitWidth: 1
            color: root.divider
          }

          ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.margins: Commons.Style.space(12)
            spacing: Commons.Style.space(8)

            Controls.TextField {
              id: search
              Layout.fillWidth: true
              placeholderText: "Search devices"
              color: root.panelText
              placeholderTextColor: root.muted
              selectByMouse: true
              Accessible.name: "Search devices"
              background: Rectangle {
                radius: Commons.Style.space(6)
                color: "#242d3c"
                border.color: search.activeFocus ? "#92caff" : root.divider
              }
            }

            Controls.ComboBox {
              Layout.fillWidth: true
              Accessible.name: "Device type"
              model: ["All types", "Lights", "Switches", "Sensors"]
              onActivated: index => {
                root.category = ["All", "Light", "Switch", "Sensor"][index]
                inventory.contentY = 0
              }
            }

            Label {
              Layout.fillWidth: true
              text: root.roomName
              font.pixelSize: Commons.Style.space(22)
              font.bold: true
            }

            Label {
              Layout.fillWidth: true
              visible: root.controls.length > 0
              color: root.muted
              text: root.controls.filter(item => item.power === true).length +
                    " of " + root.controls.length + " on"
            }

            Controls.ScrollView {
              id: inventoryScroll
              Layout.minimumHeight: 0
              Layout.preferredHeight: 0
              Layout.fillWidth: true
              Layout.fillHeight: true
              clip: true

              Flickable {
                id: inventory
                contentWidth: width
                contentHeight: rows.implicitHeight
                boundsBehavior: Flickable.StopAtBounds

                Column {
                  id: rows
                  width: inventory.width
                  spacing: Commons.Style.space(4)

                  Label {
                    width: parent.width
                    visible: !root.filtered.length
                    color: root.muted
                    wrapMode: Text.WordWrap
                    text: root.devices.length ? "No matching devices" :
                          (root.online ? "No supported devices" : "Waiting for Indigo")
                  }

                  Repeater {
                    model: root.controls
                    delegate: ColumnLayout {
                      id: device
                      required property var modelData
                      width: rows.width
                      spacing: Commons.Style.space(4)

                      RowLayout {
                        Layout.fillWidth: true
                        Label {
                          Layout.fillWidth: true
                          text: device.modelData.name
                        }
                        PinButton {
                          deviceItem: device.modelData
                        }
                        Button {
                          Layout.preferredWidth: Commons.Style.space(56)
                          text: device.modelData.power === true ? "On" :
                                (device.modelData.power === false ? "Off" : "—")
                          Accessible.name: device.modelData.name + " power"
                          enabled: root.online && typeof device.modelData.power === "boolean"
                          selected: device.modelData.power === true
                          highlight: root.amber
                          selectedText: "#252431"
                          onClicked: root.send({op: "power", id: device.modelData.id, on: !device.modelData.power})
                        }
                      }

                      RowLayout {
                        Layout.fillWidth: true
                        visible: device.modelData.category === "Light" && device.modelData.power === true &&
                                 typeof device.modelData.brightness === "number"
                        Controls.Slider {
                          id: brightness
                          Layout.fillWidth: true
                          from: 1
                          to: 100
                          stepSize: 1
                          value: device.modelData.brightness || 1
                          enabled: root.online
                          Accessible.name: device.modelData.name + " brightness"
                          onPressedChanged: {
                            if (!pressed && Math.round(value) !== device.modelData.brightness)
                              root.send({op: "brightness", id: device.modelData.id, value: Math.round(value)})
                          }
                          onMoved: {
                            if (!pressed)
                              root.send({op: "brightness", id: device.modelData.id, value: Math.round(value)})
                          }
                        }
                        Label {
                          color: root.amber
                          text: Math.round(brightness.value) + "%"
                        }
                      }

                      Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 1
                        color: root.divider
                      }
                    }
                  }

                  Heading {
                    width: parent.width
                    visible: root.sensors.length > 0
                    topPadding: Commons.Style.space(10)
                    text: "SENSORS"
                  }

                  Repeater {
                    model: root.sensors
                    delegate: RowLayout {
                      id: sensor
                      required property var modelData
                      width: rows.width
                      Label {
                        Layout.fillWidth: true
                        text: sensor.modelData.name
                      }
                      Label {
                        Layout.maximumWidth: Math.floor(parent.width * 0.42)
                        text: sensor.modelData.value || "—"
                        color: root.mint
                      }
                      PinButton {
                        deviceItem: sensor.modelData
                      }
                    }
                  }
                }
              }
            }
          }
        }

        Rectangle {
          Layout.fillWidth: true
          implicitHeight: 1
          color: root.divider
        }

        RowLayout {
          Layout.fillWidth: true
          Layout.leftMargin: Commons.Style.space(12)
          Layout.rightMargin: Commons.Style.space(8)
          Layout.topMargin: Commons.Style.space(4)
          Layout.bottomMargin: Commons.Style.space(4)

          Label {
            Layout.fillWidth: true
            text: root.status
            color: root.online ? root.mint : root.muted
          }
          Button {
            text: "Settings"
            onClicked: {
              Quickshell.execDetached(["indigo-desktop", "--setup"])
              root.close()
            }
          }
          Button {
            text: "Open desktop"
            onClicked: {
              Quickshell.execDetached(root.demo ? ["indigo-desktop", "--demo"] : ["indigo-desktop"])
              root.close()
            }
          }
        }
      }
    }
  }
}
