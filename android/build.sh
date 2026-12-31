#!/bin/sh
# Builds the Android viewer: android/build/my-txt-viewer-<version>.apk
#
# Tools (Debian packages):
#   default-jdk-headless aapt dalvik-exchange zipalign apksigner android-sdk-platform-23
#
# Android only installs an update that is signed with the same key as the installed app.
# MYTXT_KEYSTORE is the key file and MYTXT_KEYSTORE_PASS its password. Never commit either.
# Without them, a test key is made; such a build can't update a released one.
set -eu
cd "$(dirname "$0")"

SDK=${ANDROID_JAR:-/usr/lib/android-sdk/platforms/android-23/android.jar}
VERSION=$(sed -n 's/.*android:versionName="\([^"]*\)".*/\1/p' AndroidManifest.xml)
APK=build/my-txt-viewer-$VERSION.apk

rm -rf build/gen build/classes build/*.apk build/classes.dex
mkdir -p build/gen build/classes

# The app's pages go in a folder named after the version. Every version then has its own
# addresses, so the phone can't show a page it remembers from the version before.
rm -rf build/assets
mkdir -p build/assets
cp -R assets "build/assets/$VERSION"

aapt package -f -m -M AndroidManifest.xml -S res -A build/assets -I "$SDK" -J build/gen -F build/unsigned.apk -0 arsc
javac -nowarn -Xlint:-options -encoding UTF-8 -source 8 -target 8 -bootclasspath "$SDK" -d build/classes \
    build/gen/io/github/triqstr/mytxt/R.java src/io/github/triqstr/mytxt/*.java
dalvik-exchange --dex --min-sdk-version=24 --output=build/classes.dex build/classes
(cd build && aapt add unsigned.apk classes.dex >/dev/null)
zipalign -f 4 build/unsigned.apk build/aligned.apk

if [ -z "${MYTXT_KEYSTORE:-}" ]; then
    echo "No MYTXT_KEYSTORE set: signing with a test key."
    MYTXT_KEYSTORE=build/test.keystore
    MYTXT_KEYSTORE_PASS=mytxt-test
    [ -f "$MYTXT_KEYSTORE" ] || keytool -genkeypair -keystore "$MYTXT_KEYSTORE" -storepass "$MYTXT_KEYSTORE_PASS" \
        -alias mytxt -keyalg RSA -keysize 3072 -validity 10950 -dname "CN=Ward's TXT test"
fi
export MYTXT_KEYSTORE_PASS
apksigner sign --ks "$MYTXT_KEYSTORE" --ks-pass env:MYTXT_KEYSTORE_PASS --out "$APK" build/aligned.apk
rm -f build/unsigned.apk build/aligned.apk "$APK.idsig"
apksigner verify "$APK"
echo "Built android/$APK"
