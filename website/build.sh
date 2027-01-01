#!/bin/sh
# Puts the website together in the folder given (default: _site). The pictures come from docs/images.
set -eu
cd "$(dirname "$0")"
out="${1:-../_site}"
mkdir -p "$out/images/clips"
cp ../docs/images/clips/*.mp4 "$out/images/clips/"
cp -r index.html style.css site.js notebro.js writing.js writing.json moves.js pages.js lang icon.svg notebro.svg fonts "$out/"
grep -o 'images/[a-z0-9-]*\.png' index.html | sort -u | while read -r f; do cp "../docs/$f" "$out/images/"; done
# help.html, changes.html, the pages in other languages, robots.txt and sitemap.xml.
python3 pages.py "$out"
# The film in twelve languages (film/xx.mp4, film/xx.jpg) is kept in site/film of the website repository only.
