#!/bin/sh
# Runs the viewer's tests on this computer (no phone needed).
# Debian packages: nodejs default-jdk-headless libandroid-json-java
set -eu
cd "$(dirname "$0")"
JSON=${JSON_JAR:-/usr/share/java/com.android.json.jar}
node --test tests/notes.test.js
mkdir -p build/test
javac -encoding UTF-8 -cp "$JSON" -d build/test src/io/github/triqstr/mytxt/NoteStore.java tests/NoteStoreTest.java
java -cp "build/test:$JSON" io.github.triqstr.mytxt.NoteStoreTest
