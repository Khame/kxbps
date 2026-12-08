// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com>
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Buttons without an underlined mnemonic.
// The style paints labels with `Qt::TextShowMnemonic`, so the `&` is drawn as an
// underline and no font or style hint helps. The proxy drops the `&` it forwards.

#include "style_shim.h"

#include <QApplication>
#include <QProxyStyle>
#include <QStyle>
#include <QStyleOption>
#include <QStyleOptionButton>
#include <QString>

namespace {

// Drops the `&` mnemonic markers; `&&` becomes one literal `&`.
QString labelWithoutMnemonics(const QString &text)
{
    QString plain;
    plain.reserve(text.size());
    for (qsizetype i = 0; i < text.size(); ++i) {
        if (text.at(i) != QLatin1Char('&')) {
            plain.append(text.at(i));
        } else if (i + 1 < text.size() && text.at(i + 1) == QLatin1Char('&')) {
            plain.append(QLatin1Char('&'));
            ++i;
        }
    }
    return plain;
}

class PlainButtonStyle : public QProxyStyle
{
public:
    explicit PlainButtonStyle(const QString &key)
        : QProxyStyle(key)
    {
    }

    void drawControl(ControlElement element, const QStyleOption *option, QPainter *painter,
                     const QWidget *widget) const override
    {
        // Bevel and label are separate elements a style may paint in one call.
        if (element == CE_PushButton || element == CE_PushButtonLabel) {
            if (const auto *button = qstyleoption_cast<const QStyleOptionButton *>(option)) {
                if (button->text.contains(QLatin1Char('&'))) {
                    QStyleOptionButton plain(*button);
                    plain.text = labelWithoutMnemonics(button->text);
                    QProxyStyle::drawControl(element, &plain, painter, widget);
                    return;
                }
            }
        }
        QProxyStyle::drawControl(element, option, painter, widget);
    }
};

} // namespace

void kxbps_set_plain_buttons()
{
    const QStyle *current = QApplication::style();
    if (!current) {
        return;
    }

    // A fresh style of the same kind: `QProxyStyle` takes ownership of the style
    // it wraps. An unknown key falls back to the desktop style.
    QApplication::setStyle(new PlainButtonStyle(current->objectName()));
}
