// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
// SPDX-License-Identifier: GPL-3.0-or-later

// The manual in the user's language.

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.ki18n 1.0
import "../components"

Item {
    id: view

    // The window's shortcut table.
    // One list, so help and bindings agree.
    property var shortcutTable: []

    signal aboutRequested()

    readonly property var sections: [
        {
            heading: i18nd("kxbps", "What KXbps does"),
            paragraphs: [
                i18nd("kxbps", "KXbps is a window onto xbps, the Void Linux package manager. Every package, version, size and error comes from an xbps command."),
                i18nd("kxbps", "It installs, updates and removes packages, switches the mirror and adds repositories. It asks for authorisation through polkit before it changes anything."),
                i18nd("kxbps", "Only one KXbps runs per user. A second launch brings the first window forward and forwards the requested page and filter. When an update replaces KXbps itself, the window offers a restart.")
            ]
        },
        {
            heading: i18nd("kxbps", "Filters"),
            paragraphs: [
                i18nd("kxbps", "The sidebar chooses the set the table shows. The search field narrows that set.")
            ],
            bullets: [
                i18nd("kxbps", "Installed: packages installed on the system."),
                i18nd("kxbps", "Upgradable: installed packages with a newer version in the repository."),
                i18nd("kxbps", "Available: repository packages, read fresh when the window starts. Typing filters them in place; a pattern with regex syntax is sent to xbps."),
                i18nd("kxbps", "Marked: packages in the queue."),
                i18nd("kxbps", "Manually installed: packages installed on purpose, not as a dependency."),
                i18nd("kxbps", "Orphans: packages installed as a dependency that nothing needs now."),
                i18nd("kxbps", "Held: packages xbps keeps at their current version.")
            ]
        },
        {
            heading: i18nd("kxbps", "The details pane"),
            paragraphs: [
                i18nd("kxbps", "Selecting a row opens the pane on the right. It describes one package and holds the actions that need a selection.")
            ],
            bullets: [
                i18nd("kxbps", "Package: version, state, hold and the repository it comes from. The version reads installed → available."),
                i18nd("kxbps", "Build: license, maintainer, architecture and the homepage, which opens in the browser."),
                i18nd("kxbps", "System: the install date and the size, download → on disk."),
                i18nd("kxbps", "Dependencies: Depends and Required by list the names xbps reports; an empty list says so."),
                i18nd("kxbps", "The row of buttons at the bottom queues the package, opens its file list, reinstalls it or holds it.")
            ]
        },
        {
            heading: i18nd("kxbps", "The queue and the plan"),
            paragraphs: [
                i18nd("kxbps", "A click on a row adds the package to the queue; the same click removes it. Apply runs the queue."),
                i18nd("kxbps", "Before anything is written, xbps runs a dry run. The plan shows the packages, the actions and the exact bytes to download and install."),
                i18nd("kxbps", "If xbps refuses the plan, the reason appears and nothing runs. The status strip keeps the result until the queue changes.")
            ]
        },
        {
            heading: i18nd("kxbps", "Installing from a file"),
            paragraphs: [
                i18nd("kxbps", "The queue page has an Install from file… action. It opens a file picker."),
                i18nd("kxbps", "The chosen .xbps file joins the queue like a package from a repository. Nothing is written until you apply the plan."),
                i18nd("kxbps", "On apply, KXbps copies the file into ~/.local/share/kxbps/local-repo/, indexes it with xbps-rindex -a and passes that directory to the transaction with --repository. Dependencies still resolve from the system. A successful transaction deletes the copy; the file you picked stays where it is.")
            ]
        },
        {
            heading: i18nd("kxbps", "History"),
            paragraphs: [
                i18nd("kxbps", "Every finished transaction is kept in history.json, newest first, with its commands, packages and result."),
                i18nd("kxbps", "Selecting an entry shows its commands and packages; Back returns to the list.")
            ]
        },
        {
            heading: i18nd("kxbps", "The xbps log"),
            paragraphs: [
                i18nd("kxbps", "The log drawer at the bottom of the window shows the raw output of every xbps command. Lines are not translated."),
                i18nd("kxbps", "It opens when a transaction starts. The button in the status strip opens and closes it, and the top edge can be dragged to resize."),
                i18nd("kxbps", "If a command fails, the last lines carry the reason xbps printed.")
            ]
        },
        {
            heading: i18nd("kxbps", "Updates"),
            paragraphs: [
                i18nd("kxbps", "KXbps checks for updates on the schedule set in Settings: at a fixed interval, once a day at a set time, or only when you ask."),
                i18nd("kxbps", "A check that is not due starts no process. The timer runs while KXbps runs; with the window closed nothing checks unless the autostart entry starts KXbps in the tray."),
                i18nd("kxbps", "The check fetches the repository indexes into memory. It needs no password and writes nothing. The Available list is refreshed the same way on the same clock, which is how a package added to a repository shows up without a sync."),
                i18nd("kxbps", "When updates are waiting, the tray icon shows an arrow and the KXbps button on the taskbar shows how many there are."),
                i18nd("kxbps", "The button on this page is the real sync: it runs xbps-install -S through polkit, writes the indexes to disk and asks for the password. Every later read then sees the new packages, in this window and in a terminal."),
                i18nd("kxbps", "Notifications are optional. Settings can turn them off, and then only the tray icon reports.")
            ]
        },
        {
            heading: i18nd("kxbps", "Mirrors and repositories"),
            paragraphs: [
                i18nd("kxbps", "The Mirrors page lists the mirrors and shows the one the system uses. Switching rewrites the main repository and every sub-repository (multilib, nonfree, debug, musl) whose base is in the packaged mirror list. A third-party repository is left alone, and the path after /current is kept."),
                i18nd("kxbps", "The Repositories page lists the files in /etc/xbps.d. Adding a repository tests its URL first; a failed sync removes the file again. Disabling an official extra that has both an /etc override and its void-repo-* package asks for the password once.")
            ]
        },
        {
            heading: i18nd("kxbps", "Authorisation"),
            paragraphs: [
                i18nd("kxbps", "Reading package lists needs no root."),
                i18nd("kxbps", "Syncing the repository indexes writes the index files. It asks for the password as well."),
                i18nd("kxbps", "Installing, removing, changing the mirror and adding a repository need authorisation through polkit. The password prompt belongs to the system."),
                i18nd("kxbps", "A whole plan runs under one authorisation through a privileged helper. A mixed plan asks for the password once."),
                i18nd("kxbps", "If the prompt is dismissed or refused, the status strip says so and nothing changes.")
            ]
        },
        {
            heading: i18nd("kxbps", "Settings"),
            paragraphs: [
                i18nd("kxbps", "The Settings page has three cards: General, Updates and Cache. It sets when KXbps checks for updates, whether it starts with the session and which notifications it shows."),
                i18nd("kxbps", "Appearance chooses System, Light or Dark; System follows the desktop. The log timestamps can be shown or hidden."),
                i18nd("kxbps", "Start with the session writes an autostart entry. The other settings and the chosen mirror are saved in the data directory.")
            ]
        },
        {
            heading: i18nd("kxbps", "Cache"),
            paragraphs: [
                i18nd("kxbps", "The cache card shows how much space the downloaded package archives in /var/cache/xbps take."),
                i18nd("kxbps", "Clean outdated packages drops archives no repository offers any more. Clean packages not installed drops the cached archives of packages that are not installed. Neither uninstalls anything.")
            ]
        },
        {
            heading: i18nd("kxbps", "Where KXbps keeps its data"),
            paragraphs: [
                i18nd("kxbps", "The queue, the preferences and the chosen mirror are kept in ~/.local/share/kxbps/."),
                i18nd("kxbps", "The history is kept in the same directory as history.json."),
                i18nd("kxbps", "xbps reads its configuration from /etc/xbps.d.")
            ]
        },
        {
            heading: i18nd("kxbps", "More"),
            paragraphs: [
                i18nd("kxbps", "The manual page, man kxbps, covers the command line."),
                i18nd("kxbps", "The About box sits at the bottom of this page.")
            ]
        }
    ]

    // The measure.
    readonly property real readingWidth:
        Math.min(parent.width - Kirigami.Units.largeSpacing * 2,
                 Kirigami.Units.gridUnit * 34)

    // A bullet: term plus explanation.
    function bulletHtml(text) {
        const at = text.indexOf(": ")
        if (at <= 0) {
            return escapeHtml(text)
        }
        return "<b>" + escapeHtml(text.slice(0, at)) + "</b>: " + escapeHtml(text.slice(at + 2))
    }

    // Plain text, but StyledText parses markup.
    // `~/.local/share` is safe; `<` is not.
    function escapeHtml(text) {
        return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    }

    QQC2.ScrollView {
        anchors.fill: parent
        clip: true
        // A column of text.
        // No horizontal scroll bar.
        contentWidth: availableWidth
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

        ColumnLayout {
            x: Math.max(Kirigami.Units.largeSpacing,
                        (parent.width - view.readingWidth) / 2)
            y: Kirigami.Units.largeSpacing
            width: view.readingWidth
            // Rhythm comes from the delegate.
            // The rule sits evenly between sections.
            spacing: 0

            Repeater {
                model: view.sections

                delegate: ColumnLayout {
                    id: section
                    required property var modelData
                    required property int index
                    Layout.fillWidth: true
                    spacing: 0

                    // The rule separates sections.
                    // No box, no colour.
                    Kirigami.Separator {
                        Layout.fillWidth: true
                        Layout.topMargin: section.index === 0 ? 0 : Kirigami.Units.gridUnit
                        Layout.bottomMargin: Kirigami.Units.gridUnit * 0.75
                        visible: section.index > 0
                    }

                    Kirigami.Heading {
                        Layout.fillWidth: true
                        Layout.bottomMargin: Kirigami.Units.smallSpacing
                        level: 2
                        text: section.modelData.heading
                        wrapMode: Text.WordWrap
                    }

                    // Paragraphs form one block with air.
                    // The block starts tight under the heading.
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.smallSpacing * 2

                        Repeater {
                            model: section.modelData.paragraphs

                            delegate: QQC2.Label {
                                required property string modelData
                                Layout.fillWidth: true
                                text: modelData
                                textFormat: Text.PlainText
                                wrapMode: Text.WordWrap
                            }
                        }
                    }

                    // The list is indented from the paragraph.
                    // One lane lines up the terms.
                    ColumnLayout {
                        Layout.fillWidth: true
                        Layout.leftMargin: Kirigami.Units.largeSpacing
                        Layout.topMargin: Kirigami.Units.smallSpacing * 2
                        spacing: Kirigami.Units.smallSpacing
                        visible: section.modelData.bullets !== undefined
                                 && section.modelData.bullets.length > 0

                        Repeater {
                            model: section.modelData.bullets

                            delegate: RowLayout {
                                required property string modelData
                                Layout.fillWidth: true
                                spacing: Kirigami.Units.smallSpacing

                                QQC2.Label {
                                    Layout.alignment: Qt.AlignTop
                                    text: "•"
                                    color: Kirigami.Theme.disabledTextColor
                                }

                                QQC2.Label {
                                    Layout.fillWidth: true
                                    text: view.bulletHtml(modelData)
                                    textFormat: Text.StyledText
                                    wrapMode: Text.WordWrap
                                }
                            }
                        }
                    }
                }
            }

            // Keys, in table order.
            // A handlerless row belongs elsewhere.
            // Still listed here.
            ColumnLayout {
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.gridUnit
                spacing: Kirigami.Units.smallSpacing

                Kirigami.Separator {
                    Layout.fillWidth: true
                    Layout.bottomMargin: Kirigami.Units.gridUnit * 0.75
                }

                Kirigami.Heading {
                    Layout.fillWidth: true
                    Layout.bottomMargin: Kirigami.Units.smallSpacing
                    level: 2
                    text: i18nd("kxbps", "Keyboard shortcuts")
                }

                Repeater {
                    model: view.shortcutTable

                    delegate: RowLayout {
                        required property var modelData
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.largeSpacing

                        QQC2.Label {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            text: modelData.description
                            wrapMode: Text.WordWrap
                        }

                        // Qt words the sequence, not hand-typed text.
                        // Platform and layout decide.
                        QQC2.Label {
                            id: keyLabel
                            Layout.alignment: Qt.AlignRight | Qt.AlignTop
                            text: probe.nativeText
                            font.family: fixedFontFamily
                            color: Kirigami.Theme.disabledTextColor
                        }

                        // Disabled: labels the row, takes no key.
                        Shortcut {
                            id: probe
                            enabled: false
                            sequences: [modelData.keys]
                        }
                    }
                }
            }

            Kirigami.Separator {
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.gridUnit
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: Kirigami.Units.largeSpacing

                QQC2.Label {
                    Layout.fillWidth: true
                    text: i18nd("kxbps", "KXbps is a native KDE package manager for Void Linux. It reads and changes the system through xbps.")
                    color: Kirigami.Theme.disabledTextColor
                    wrapMode: Text.WordWrap
                }

                ActionButton {
                    caption: i18nd("kxbps", "About KXbps")
                    icon.name: "help-about"
                    onClicked: view.aboutRequested()
                }
            }

            // The scroll ends with the content.
            // Leave air under the last line.
            Item {
                Layout.preferredHeight: Kirigami.Units.gridUnit
            }
        }
    }
}
