#!/bin/sh
set -eu

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
out="$root/target/qml-tests"
mkdir -p "$out"

qmake=${QMAKE:-/usr/lib/qt6/bin/qmake6}
moc=$("$qmake" -query QT_HOST_LIBEXECS)/moc
[ -x "$moc" ] || moc=/usr/lib/qt6/libexec/moc

"$moc" "$here/runner/setup.h" -o "$out/moc_setup.cpp"

cxxflags=$(pkg-config --cflags Qt6QuickTest Qt6Quick Qt6Qml Qt6Core Qt6Gui)
cxxlibs=$(pkg-config --libs Qt6QuickTest Qt6Quick Qt6Qml Qt6Core Qt6Gui)
if pkg-config --exists KF6I18nQml; then
    cxxflags="$cxxflags $(pkg-config --cflags KF6I18nQml)"
    cxxlibs="$cxxlibs $(pkg-config --libs KF6I18nQml)"
else
    cxxflags="$cxxflags -I/usr/include/KF6/KI18nQml -I/usr/include/KF6/KI18n"
    cxxlibs="$cxxlibs -lKF6I18nQml -lKF6I18n"
fi

g++ -fPIC -std=c++17 \
    "$here/runner/main.cpp" "$here/runner/setup.cpp" "$out/moc_setup.cpp" \
    -o "$out/runner" $cxxflags $cxxlibs

QT_QPA_PLATFORM=offscreen "$out/runner" -input "$here" "$@"
