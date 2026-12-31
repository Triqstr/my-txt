#!/bin/sh
# Builds the Android viewer: android/build/my-txt-viewer-<version>.apk
#
# Tools: default-jdk-headless (Debian package), and one of these:
#   - Google's Android tools in ~/Android/Sdk (or in $ANDROID_HOME): build-tools and a platform
#   - the Debian packages aapt dalvik-exchange zipalign apksigner android-sdk-platform-23
#
# Android only installs an update that is signed with the same key as the installed app.
# MYTXT_KEYSTORE is the key file, with its full path. The script asks for its password
# (or takes it from MYTXT_KEYSTORE_PASS). Never commit either.
# Without them, a test key is made; such a build can't update a released one.
set -eu
cd "$(dirname "$0")"

# Use the newest of Google's tools if they are there, otherwise Debian's.
GOOGLE=${ANDROID_HOME:-$HOME/Android/Sdk}
TOOLS=$(ls -d "$GOOGLE"/build-tools/*/ 2>/dev/null | sort -V | tail -n 1)
JAR=$(ls "$GOOGLE"/platforms/android-*/android.jar 2>/dev/null | sort -V | tail -n 1)
if [ -n "$TOOLS" ] && [ -n "$JAR" ]; then
    PATH=${TOOLS%/}:$PATH
else
    JAR=/usr/lib/android-sdk/platforms/android-23/android.jar
fi
SDK=${ANDROID_JAR:-$JAR}

# Say what is missing before anything is built.
for tool in javac keytool aapt zipalign apksigner; do
    command -v "$tool" >/dev/null || { echo "Missing tool: $tool (see the top of android/build.sh)"; exit 1; }
done
[ -f "$SDK" ] || { echo "Missing file: $SDK (see the top of android/build.sh)"; exit 1; }
if [ -n "${MYTXT_KEYSTORE:-}" ]; then
    [ -f "$MYTXT_KEYSTORE" ] || { echo "Key file not found: $MYTXT_KEYSTORE (give its full path)"; exit 1; }
    if [ -z "${MYTXT_KEYSTORE_PASS:-}" ]; then
        printf 'Key password (it does not show while you type): '
        trap 'stty echo' EXIT
        trap 'exit 1' INT TERM
        stty -echo
        read -r MYTXT_KEYSTORE_PASS
        stty echo
        trap - EXIT INT TERM
        echo
    fi
fi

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
if command -v d8 >/dev/null; then
    find build/classes -name '*.class' -exec d8 --min-api 24 --lib "$SDK" --output build {} +
else
    dalvik-exchange --dex --min-sdk-version=24 --output=build/classes.dex build/classes
fi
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
apksigner verify --print-certs "$APK" | grep -E 'certificate (DN|SHA-256)'
echo "Built android/$APK"
