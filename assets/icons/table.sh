#!/bin/sh
# Writes the list of icons the app builds in. Run after adding an SVG here.
cd "$(dirname "$0")"
{
  echo "["
  for f in *.svg; do
    echo "    (\"${f%.svg}\", include_bytes!(\"../../../../assets/icons/$f\") as &[u8]),"
  done
  echo "]"
} > ../../crates/gc-app/src/app/icons_table.rs
