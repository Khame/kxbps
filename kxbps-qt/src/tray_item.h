// SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <khame.dev@protonmail.com> SPDX-
// License-Identifier: GPL-3.0-or-later The tray QObject itself.

#pragma once

#include <QAction>
#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QMenu>
#include <QObject>
#include <QPoint>
#include <QString>
#include <QTimer>
#include <QVariant>

#include <KLocalizedString>
#include <KStatusNotifierItem>

#include <memory>

namespace kxbps_tray
{
constexpr auto APP_TITLE = "KXbps";
constexpr auto ITEM_ID = "io.github.khame.kxbps";

/// The icon name the packaging installs, in both states.
inline QString icon_name(bool waiting)
{
    return waiting ? QStringLiteral("kxbps-tray-updates-symbolic")
                   : QStringLiteral("kxbps-tray-symbolic");
}
} // namespace kxbps_tray

/// The tray icon and its two-entry context menu.
class KxbpsTray : public QObject
{
    Q_OBJECT
    Q_PROPERTY(int updateCount READ updateCount WRITE setUpdateCount NOTIFY updateCountChanged)
    Q_PROPERTY(bool registered READ registered NOTIFY registeredChanged)

public:
    explicit KxbpsTray(QObject *parent = nullptr)
        : QObject(parent)
        , m_item(new KStatusNotifierItem(QString::fromUtf8(kxbps_tray::ITEM_ID), this))
        , m_watch(new QTimer(this))
    {
        // The standard Quit/Configure entries belong to an application with its own menu;
        // this one has exactly two entries, and the window decides what they mean.
        m_item->setStandardActionsEnabled(false);
        m_item->setCategory(KStatusNotifierItem::ApplicationStatus);
        m_item->setStatus(KStatusNotifierItem::Active);
        m_item->setTitle(QString::fromUtf8(kxbps_tray::APP_TITLE));

        QMenu *menu = m_item->contextMenu();
        QAction *open = menu->addAction(i18nd("kxbps", "Open KXbps"));
        QAction *quit = menu->addAction(i18nd("kxbps", "Quit"));
        connect(open, &QAction::triggered, this, &KxbpsTray::showRequested);
        connect(quit, &QAction::triggered, this, &KxbpsTray::quitRequested);
        // A left click is an activation, not a menu: the host reports it here.
        connect(m_item,
                &KStatusNotifierItem::activateRequested,
                this,
                [this](bool active, const QPoint &) {
                    if (active) {
                        Q_EMIT showRequested();
                    }
                });

        refreshIcon();

        // KStatusNotifierItem registers once, at construction, and gives up for good
        // when the watcher cannot answer yet; nothing in the library re-registers while
        // the watcher keeps its bus name. The item is therefore watched here and its
        // own connection re-registered, never destroyed.
        m_watch->setInterval(FAST_INTERVAL_MS);
        connect(m_watch, &QTimer::timeout, this, &KxbpsTray::verify);
        m_watch->start();
    }

    int updateCount() const
    {
        return m_count;
    }

    /// The same count the window shows; zero is the plain icon.
    void setUpdateCount(int count)
    {
        if (count == m_count) {
            return;
        }
        m_count = count;
        refreshIcon();
        Q_EMIT updateCountChanged();
    }

    /// Whether the watcher lists this icon right now.
    bool registered() const
    {
        return m_registered;
    }

Q_SIGNALS:
    /// The icon was activated, or "Open KXbps" was chosen.
    void showRequested();
    /// "Quit" was chosen.
    void quitRequested();
    void updateCountChanged();
    void registeredChanged();

private:
    static constexpr int TIMEOUT_MS = 1500;
    static constexpr int FAST_INTERVAL_MS = 1000;
    static constexpr int SLOW_INTERVAL_MS = 5000;

    void refreshIcon()
    {
        const bool waiting = m_count > 0;
        m_item->setIconByName(kxbps_tray::icon_name(waiting));
        // `i18ndp` substitutes the count into `%1` itself.
        const QString subtitle = waiting
            ? i18ndp("kxbps", "%1 package can be updated.", "%1 packages can be updated.", m_count)
            : QString();
        m_item->setToolTip(QString(), QString::fromUtf8(kxbps_tray::APP_TITLE), subtitle);
    }

    void setRegistered(bool value)
    {
        if (m_registered == value) {
            return;
        }
        m_registered = value;
        // A registered icon is re-checked rarely; a missing one every second.
        m_watch->setInterval(value ? SLOW_INTERVAL_MS : FAST_INTERVAL_MS);
        Q_EMIT registeredChanged();
    }

    /// One async question to the watcher; a second one never overlaps.
    void verify()
    {
        if (m_cycle) {
            return;
        }
        m_cycle = true;
        QDBusMessage msg = QDBusMessage::createMethodCall(QStringLiteral("org.kde.StatusNotifierWatcher"),
                                                          QStringLiteral("/StatusNotifierWatcher"),
                                                          QStringLiteral("org.freedesktop.DBus.Properties"),
                                                          QStringLiteral("Get"));
        msg.setArguments({QStringLiteral("org.kde.StatusNotifierWatcher"),
                          QStringLiteral("RegisteredStatusNotifierItems")});
        auto *call = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, TIMEOUT_MS), this);
        connect(call, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *watcher) {
            watcher->deleteLater();
            const QDBusPendingReply<QVariant> reply = *watcher;
            if (reply.isError()) {
                // No service, no object yet, or no answer: the icon cannot be listed.
                m_cycle = false;
                setRegistered(false);
                return;
            }
            const QStringList items = reply.value().toStringList();
            if (!m_service.isEmpty()) {
                for (const QString &entry : items) {
                    if (entry.startsWith(m_service + QLatin1Char('/'))) {
                        m_cycle = false;
                        setRegistered(true);
                        return;
                    }
                }
            }
            setRegistered(false);
            if (m_service.isEmpty()) {
                discover();
            } else {
                reRegister();
            }
        });
    }

    /// Finds the bus name of the connection the item exported itself on. The library
    /// keeps it private, so it is the only connection of this process that answers on
    /// `/StatusNotifierItem`.
    void discover()
    {
        QDBusMessage msg = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.DBus"),
                                                          QStringLiteral("/org/freedesktop/DBus"),
                                                          QStringLiteral("org.freedesktop.DBus"),
                                                          QStringLiteral("ListNames"));
        auto *call = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, TIMEOUT_MS), this);
        connect(call, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *watcher) {
            watcher->deleteLater();
            const QDBusPendingReply<QStringList> reply = *watcher;
            if (reply.isError()) {
                m_cycle = false;
                return;
            }
            const QString main = QDBusConnection::sessionBus().baseService();
            QStringList candidates;
            for (const QString &name : reply.value()) {
                if (name.startsWith(QLatin1Char(':')) && name != main) {
                    candidates.append(name);
                }
            }
            probePids(candidates);
        });
    }

    void probePids(const QStringList &names)
    {
        if (names.isEmpty()) {
            m_cycle = false;
            return;
        }
        auto remaining = std::make_shared<int>(names.size());
        auto ours = std::make_shared<QStringList>();
        for (const QString &name : names) {
            QDBusMessage msg = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.DBus"),
                                                              QStringLiteral("/org/freedesktop/DBus"),
                                                              QStringLiteral("org.freedesktop.DBus"),
                                                              QStringLiteral("GetConnectionUnixProcessID"));
            msg.setArguments({name});
            auto *call = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, TIMEOUT_MS), this);
            connect(call,
                    &QDBusPendingCallWatcher::finished,
                    this,
                    [this, remaining, ours, name](QDBusPendingCallWatcher *watcher) {
                        watcher->deleteLater();
                        const QDBusPendingReply<uint> reply = *watcher;
                        if (!reply.isError()
                            && reply.value() == static_cast<uint>(QCoreApplication::applicationPid())) {
                            ours->append(name);
                        }
                        if (--*remaining == 0) {
                            probeInterface(*ours, 0, std::make_shared<QStringList>());
                        }
                    });
        }
    }

    /// Walks the process's connections and keeps the ones that expose this very item:
    /// the `Id` property is what tells two items of one process apart.
    void probeInterface(const QStringList &candidates, int index, const std::shared_ptr<QStringList> &matches)
    {
        if (index >= candidates.size()) {
            finishDiscovery(*matches);
            return;
        }
        QDBusMessage msg = QDBusMessage::createMethodCall(candidates.at(index),
                                                          QStringLiteral("/StatusNotifierItem"),
                                                          QStringLiteral("org.freedesktop.DBus.Introspectable"),
                                                          QStringLiteral("Introspect"));
        auto *call = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, TIMEOUT_MS), this);
        connect(call,
                &QDBusPendingCallWatcher::finished,
                this,
                [this, candidates, index, matches](QDBusPendingCallWatcher *watcher) {
                    watcher->deleteLater();
                    const QDBusPendingReply<QString> reply = *watcher;
                    if (reply.isError() || !reply.value().contains(QStringLiteral("org.kde.StatusNotifierItem"))) {
                        probeInterface(candidates, index + 1, matches);
                        return;
                    }
                    QDBusMessage idMsg =
                        QDBusMessage::createMethodCall(candidates.at(index),
                                                       QStringLiteral("/StatusNotifierItem"),
                                                       QStringLiteral("org.freedesktop.DBus.Properties"),
                                                       QStringLiteral("Get"));
                    idMsg.setArguments({QStringLiteral("org.kde.StatusNotifierItem"), QStringLiteral("Id")});
                    auto *idCall =
                        new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(idMsg, TIMEOUT_MS), this);
                    connect(idCall,
                            &QDBusPendingCallWatcher::finished,
                            this,
                            [this, candidates, index, matches](QDBusPendingCallWatcher *idWatcher) {
                                idWatcher->deleteLater();
                                const QDBusPendingReply<QVariant> idReply = *idWatcher;
                                if (!idReply.isError() && idReply.value().toString() == m_item->id()) {
                                    matches->append(candidates.at(index));
                                }
                                probeInterface(candidates, index + 1, matches);
                            });
                });
    }

    void finishDiscovery(const QStringList &matches)
    {
        if (matches.size() == 1) {
            m_service = matches.first();
            reRegister();
            return;
        }
        if (matches.size() > 1 && !m_warned) {
            m_warned = true;
            qWarning("kxbps: %lld status notifier items carry this id; leaving the icon alone",
                     static_cast<long long>(matches.size()));
        }
        m_cycle = false;
    }

    void reRegister()
    {
        QDBusMessage msg = QDBusMessage::createMethodCall(QStringLiteral("org.kde.StatusNotifierWatcher"),
                                                          QStringLiteral("/StatusNotifierWatcher"),
                                                          QStringLiteral("org.kde.StatusNotifierWatcher"),
                                                          QStringLiteral("RegisterStatusNotifierItem"));
        msg.setArguments({m_service});
        auto *call = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, TIMEOUT_MS), this);
        connect(call, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *watcher) {
            watcher->deleteLater();
            m_cycle = false;
            const QDBusPendingReply<> reply = *watcher;
            // The watcher answers on the next tick; a refusal here is not fatal, the
            // watch keeps asking.
            if (reply.isError() && !m_warned) {
                m_warned = true;
                qWarning("kxbps: tray registration refused: %s", qPrintable(reply.error().name()));
            }
        });
    }

    KStatusNotifierItem *m_item;
    QTimer *m_watch;
    QString m_service;
    int m_count = 0;
    bool m_registered = false;
    bool m_cycle = false;
    bool m_warned = false;
};
