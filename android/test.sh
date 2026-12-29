#!/bin/sh
# Runs the viewer's tests on this computer (no phone needed).
# Needs Rust, and the Debian packages nodejs default-jdk-headless libandroid-json-java
set -eu
cd "$(dirname "$0")"
JSON=${JSON_JAR:-/usr/share/java/com.android.json.jar}
node --test tests/notes.test.js
mkdir -p build/test
javac -encoding UTF-8 -cp "$JSON" -d build/test src/io/github/triqstr/mytxt/NoteStore.java \
    src/io/github/triqstr/mytxt/SyncClient.java tests/*.java
java -cp "build/test:$JSON" io.github.triqstr.mytxt.NoteStoreTest

# Phone sync: the phone's code gets notes from the Linux app's code, over a real connection.
NOTES=$(mktemp -d)
echo "Hello" > "$NOTES/Home.txt"
MYTXT_TEST_SYNC="$NOTES" cargo test --no-default-features -- --ignored serve_the_phone_test >"$NOTES/.log" 2>&1 &
java -cp "build/test:$JSON" io.github.triqstr.mytxt.SyncClientTest "$NOTES" || { cat "$NOTES/.log"; exit 1; }
wait
rm -r "$NOTES"
