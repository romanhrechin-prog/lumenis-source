#!/usr/bin/env bash
# Кроки випуску. Запускають їх .github/workflows, а порядок описано в release/README.md.
set -euo pipefail
cd "$(dirname "$0")/.."
REPO=romanhrechin-prog/lumenis-releases
BUNDLE=target/release/bundle/rpm

# Опублікований update.json каналу або нічого, якщо в каналі порожньо.
manifest_of() {
  gh release download channels --repo "$REPO" --pattern "$1.json" --output - 2>/dev/null || true
}

# Чи опубліковано версію $1.
published() {
  gh release view "v$1" --repo "$REPO" >/dev/null 2>&1
}

case "$1" in
  prepare)
    sudo apt-get update -qq
    sudo apt-get install -y -qq libwebkit2gtk-4.1-dev librsvg2-dev libssl-dev pkg-config rpm appstream
    appstreamcli validate --no-net src-tauri/linux/*.metainfo.xml
    npm ci
    node release/manifest.mjs check
    ;;

  # build папка [версія]: інша версія потрібна лише для проби.
  build)
    rm -rf "$BUNDLE" && mkdir -p "$2"
    npx tauri build ${3:+--config "{\"version\":\"$3\"}"}
    cp "$BUNDLE"/*.rpm "$2/"
    ;;

  # sign папка: підписує нову версію й готує до неї update.json. Ключ потрібен лише тут.
  sign)
    version=$(node release/manifest.mjs check)
    file="$2/Lumenis-$version-1.x86_64.rpm"
    npx tauri signer sign --app-version "$version" "$file" >/dev/null
    node release/manifest.mjs write "$file" "$2/update.json"
    ;;

  # old папка: завантажує версії, які зараз мають користувачі обох каналів.
  old)
    mkdir -p "$2/old"
    for channel in stable beta; do
      version=$(manifest_of "$channel" | jq -r '.version // empty')
      if [ -n "$version" ] && [ "$version" != 0.0.0 ]; then
        gh release download "v$version" --repo "$REPO" --pattern 'Lumenis-*.rpm' --dir "$2/old" --skip-existing
      fi
    done
    ;;

  # try папка: оновлює кожну версію з «old» до нової в чистій Fedora.
  try)
    version=$(node release/manifest.mjs check)
    for old in "$2"/old/*.rpm; do
      echo "== $(basename "$old") → $version"
      rm -rf "$2/try" && mkdir -p "$2/try" "$2/screenshots" && chmod 777 "$2/screenshots"
      cp "$old" "$2/try/old.rpm"
      cp "$2/Lumenis-$version-1.x86_64.rpm" "$2/try/new.rpm"
      cp "$2/update.json" "$2/try/"
      docker run --rm --sysctl net.ipv4.ip_unprivileged_port_start=0 -e SCREENSHOTS=/screenshots \
        -v "$PWD/release:/release:ro" -v "$(realpath "$2/try"):/packages:ro" -v "$(realpath "$2/screenshots"):/screenshots" \
        fedora:latest bash /release/fedora.sh
    done
    ;;

  # fresh: чи можна видати нинішню версію. Видану раніше замінювати не можна.
  fresh)
    version=$(node release/manifest.mjs check)
    if published "$version"; then
      echo "Версію $version уже опубліковано. Збільш номер у Cargo.toml і package.json." >&2
      exit 1
    fi
    last=$(manifest_of beta | jq -r '.version // "0.0.0"')
    if [ "$(printf '%s\n' "$last" "$version" | sort -V | tail -1)" != "$version" ]; then
      echo "У бета-каналі вже новіша версія $last." >&2
      exit 1
    fi
    ;;

  # publish папка: викладає файли, звіряє їх і лише тоді відкриває версію бета-каналу.
  publish)
    version=$(node release/manifest.mjs check)
    file="Lumenis-$version-1.x86_64.rpm"
    jq -r .notes "$2/update.json" > "$2/notes.md"
    # Discover бере назву завантаженого файлу до першої крапки, тож із номером версії вийшло б «Lumenis-0».
    cp "$2/$file" "$2/Lumenis.rpm"
    # GPL-3.0: код іде поруч із кожним пакетом.
    git archive --format=tar.gz --prefix="Lumenis-$version/" -o "$2/Lumenis-$version-source.tar.gz" HEAD
    gh release create "v$version" --repo "$REPO" --title "Lumenis $version" --notes-file "$2/notes.md" --prerelease \
      "$2/$file" "$2/Lumenis.rpm" "$2/Lumenis-$version-source.tar.gz" "$2/update.json"
    curl -fsSL --retry 5 --retry-all-errors "$(jq -r '.platforms["linux-x86_64-rpm"].url' "$2/update.json")" -o "$2/uploaded.rpm"
    cmp "$2/$file" "$2/uploaded.rpm"
    bash "$0" channel beta "$version"
    ;;

  # channel beta|stable версія: яку версію пропонувати. «немає» — жодної.
  channel)
    channel=$2 version=$3
    work=$(mktemp -d)
    if [ "$version" = немає ]; then
      echo '{"version":"0.0.0","notes":"","platforms":{}}' > "$work/$channel.json"
    else
      if ! published "$version"; then
        echo "Версії $version немає серед опублікованих." >&2
        exit 1
      fi
      gh release download "v$version" --repo "$REPO" --pattern update.json --output "$work/$channel.json"
      if [ "$channel" = stable ] && [ "$(manifest_of beta | jq -r '.version // empty')" != "$version" ] \
        && [ "$(manifest_of stable | jq -r '.version // "0.0.0"' | cat - <(echo "$version") | sort -V | tail -1)" = "$version" ]; then
        echo "Версія $version ще не в бета-каналі або її звідти прибрано." >&2
        exit 1
      fi
    fi
    if ! gh release view channels --repo "$REPO" >/dev/null 2>&1; then
      gh release create channels --repo "$REPO" --prerelease --title "Канали оновлень" \
        --notes "Службові файли, за якими Lumenis знаходить нові версії. Завантажувати їх не потрібно."
    fi
    gh release upload channels "$work/$channel.json" --repo "$REPO" --clobber
    if [ "$channel" = stable ] && [ "$version" != немає ]; then
      gh release edit "v$version" --repo "$REPO" --prerelease=false --latest
    fi
    echo "Канал $channel: $version"
    ;;

  *)
    echo "Невідомий крок: $1" >&2
    exit 1
    ;;
esac
