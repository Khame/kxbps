// Test-only KI18n setup.
#pragma once

#include <QObject>

class QQmlEngine;

class I18nSetup : public QObject
{
    Q_OBJECT

public:
    explicit I18nSetup(QObject *parent = nullptr);

public slots:
    void qmlEngineAvailable(QQmlEngine *engine);
};
