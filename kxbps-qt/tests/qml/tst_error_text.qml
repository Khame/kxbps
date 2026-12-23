import QtQuick
import QtTest
import "../../qml/Tint.js" as Tint

Item {
    width: 400
    height: 300

    function channel(value) {
        return value <= 0.03928 ? value / 12.92
                                : Math.pow((value + 0.055) / 1.055, 2.4)
    }

    function luminance(color) {
        return 0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
    }

    function contrast(left, right) {
        const a = luminance(left)
        const b = luminance(right)
        return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
    }

    TestCase {
        name: "ErrorText"

        function test_dark_theme_error_text_is_readable() {
            const negative = Qt.rgba(218 / 255, 68 / 255, 83 / 255, 1)
            const text = Qt.rgba(252 / 255, 252 / 255, 252 / 255, 1)
            const background = Qt.rgba(41 / 255, 44 / 255, 48 / 255, 1)
            const color = Tint.errorText(negative, text)
            verify(contrast(color, background) >= 4.5,
                   "contrast " + contrast(color, background))
        }

        function test_light_theme_error_text_is_readable() {
            const negative = Qt.rgba(218 / 255, 68 / 255, 83 / 255, 1)
            const text = Qt.rgba(35 / 255, 38 / 255, 41 / 255, 1)
            const background = Qt.rgba(252 / 255, 252 / 255, 252 / 255, 1)
            const color = Tint.errorText(negative, text)
            verify(contrast(color, background) >= 4.5,
                   "contrast " + contrast(color, background))
        }
    }
}
