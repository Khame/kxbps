#include "setup.h"

#include <QQmlEngine>

#include <KLocalizedQmlContext>
#include <KLocalizedString>

I18nSetup::I18nSetup(QObject *parent)
    : QObject(parent)
{
    KLocalizedString::setApplicationDomain("kxbps");
}

void I18nSetup::qmlEngineAvailable(QQmlEngine *engine)
{
    KLocalization::setupLocalizedContext(engine);
}
