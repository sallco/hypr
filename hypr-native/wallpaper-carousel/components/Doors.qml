pragma ComponentBehavior: Bound
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

Scope {
    id: renderer
    property string displayed: ""
    property string incoming: ""
    property string first: ""
    property string second: ""
    property int front: 0
    property bool animateChange: true
    property real opening: 0
    property int readyScreens: 0

    function imageUrl(file) {
        return file ? "file://" + file.split("/").map(encodeURIComponent).join("/") : ""
    }
    function begin(file, animated) {
        if (!file || incoming || theme.running) return false
        if (file === displayed) return true
        animateChange = animated
        opening = 0
        incoming = file
        watchdog.restart()
        if (front === 0) second = file
        else first = file
        return true
    }
    function checkReady() {
        if (!incoming || motion.running || readyScreens < Quickshell.screens.length ||
                Quickshell.screens.length === 0) return
        watchdog.stop()
        if (animateChange) motion.start()
        else commit()
    }
    function commit() {
        // Promote the texture already on screen. Do not reload or replace its surface.
        front = 1 - front
        if (front === 0) second = ""
        else first = ""
        displayed = incoming
        incoming = ""
        theme.running = true
    }
    IpcHandler {
        target: "wallpaper"
        function setWallpaper(path: string, animated: bool): bool {
            return renderer.begin(path, animated)
        }
        function active(): string { return renderer.displayed }
    }
    Timer {
        id: watchdog
        interval: 5000
        onTriggered: {
            console.warn("No se pudo cargar el fondo", renderer.incoming)
            if (renderer.front === 0) renderer.second = ""
            else renderer.first = ""
            renderer.incoming = ""
        }
    }
    Variants {
        model: Quickshell.screens
        PanelWindow {
            id: layer
            required property var modelData
            screen: modelData
            color: "transparent"
            anchors { top: true; bottom: true; left: true; right: true }
            exclusionMode: ExclusionMode.Ignore
            WlrLayershell.namespace: "native-doors"
            WlrLayershell.layer: WlrLayer.Bottom
            mask: Region {}
            readonly property bool loaded: renderer.front === 0
                ? secondImage.status === Image.Ready : firstImage.status === Image.Ready
            property bool counted: false
            onLoadedChanged: {
                if (counted === loaded) return
                counted = loaded
                renderer.readyScreens += loaded ? 1 : -1
                Qt.callLater(renderer.checkReady)
            }
            Component.onDestruction: if (counted) renderer.readyScreens--
            component Picture: Item {
                required property bool active
                property alias status: picture.status
                property alias source: picture.source
                anchors.centerIn: parent
                width: active ? parent.width : Math.round(parent.width * renderer.opening)
                height: parent.height
                z: active ? 0 : 1
                clip: !active
                Image {
                    id: picture
                    anchors.centerIn: parent
                    width: layer.width
                    height: layer.height
                    // Bound the decoded image to the output, including its scale.
                    sourceSize.width: Math.ceil(layer.width * Screen.devicePixelRatio)
                    sourceSize.height: Math.ceil(layer.height * Screen.devicePixelRatio)
                    fillMode: Image.PreserveAspectCrop
                    asynchronous: true
                    cache: false
                }
            }
            Picture {
                id: firstImage
                active: renderer.front === 0
                source: renderer.imageUrl(renderer.first)
            }
            Picture {
                id: secondImage
                active: renderer.front === 1
                source: renderer.imageUrl(renderer.second)
            }
        }
    }
    NumberAnimation {
        id: motion
        target: renderer
        property: "opening"
        from: 0
        to: 1
        duration: 640
        easing.type: Easing.InOutCubic
        onFinished: renderer.commit()
    }
    Process {
        id: theme
        command: ["bash", Quickshell.shellPath("select.sh"), "--theme-only", renderer.displayed]
        onExited: (code, status) => {
            if (code !== 0) console.warn("No se pudo actualizar la paleta", code)
        }
    }
}
