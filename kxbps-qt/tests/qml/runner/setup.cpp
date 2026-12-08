#include "setup.h"

#include <QFontDatabase>
#include <QQmlContext>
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
    // The desktop fixed font.
    engine->rootContext()->setContextProperty(
        QStringLiteral("fixedFontFamily"),
        QFontDatabase::systemFont(QFontDatabase::FixedFont).family());
}
