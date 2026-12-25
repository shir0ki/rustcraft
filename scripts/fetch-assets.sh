#!/usr/bin/env bash
# Fetch official Minecraft: Java Edition client assets directly from Mojang's
# public version manifest into the local (gitignored) `assets/` directory.
#
# Notice: This repository does NOT redistribute any Mojang copyrighted files.
# Intended strictly for personal use with a legally owned copy of Minecraft: Java Edition.
#
# Usage:
#   ./scripts/fetch-assets.sh                                            # latest release client.jar
#   ./scripts/fetch-assets.sh 26.4.1                                     # specific version client.jar
#   ./scripts/fetch-assets.sh latest --audio                             # also sync vanilla OGG audio
#   ./scripts/fetch-assets.sh latest -IncludeServer -AcceptMinecraftEula # opt-in server.jar download

set -euo pipefail

cat <<'NOTICE'
========================================================================
 [NOTICE] Official Minecraft: Java Edition Ownership & EULA Reminder
 RustCraft is an independent MIT-licensed client and does NOT bundle
 Mojang assets. Only run this script if you legally own Minecraft:
 Java Edition and agree to the Minecraft EULA (https://aka.ms/MinecraftEULA).
 Tip: If the official launcher is already installed, RustCraft can
 read your local .minecraft directory read-only with zero downloads.
========================================================================
NOTICE

VERSION="latest"
WITH_AUDIO=0
INCLUDE_SERVER=0
ACCEPT_EULA=0

for arg in "$@"; do
  case "$arg" in
    --audio|-WithAudio)
      WITH_AUDIO=1
      ;;
    --include-server|-IncludeServer)
      INCLUDE_SERVER=1
      ;;
    --accept-minecraft-eula|-AcceptMinecraftEula)
      ACCEPT_EULA=1
      ;;
    -*)
      echo "[assets] Unknown option: $arg" >&2
      exit 1
      ;;
    *)
      VERSION="$arg"
      ;;
  esac
done

if [[ "$INCLUDE_SERVER" -eq 1 && "$ACCEPT_EULA" -ne 1 ]]; then
  echo "[assets] Error: downloading server.jar requires explicitly passing -AcceptMinecraftEula (or --accept-minecraft-eula) to confirm acceptance of https://aka.ms/MinecraftEULA." >&2
  exit 1
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${RUSTCRAFT_ASSETS_DIR:-$REPO_ROOT/assets}"
mkdir -p "$OUT_DIR"

if ! command -v python3 >/dev/null 2>&1; then
  echo "[assets] Error: python3 is required to parse the Mojang JSON manifest." >&2
  exit 1
fi

python3 - "$VERSION" "$OUT_DIR" "$WITH_AUDIO" "$INCLUDE_SERVER" <<'PY'
import hashlib, json, os, sys, urllib.request

version_req, out_dir, with_audio, include_server = (
    sys.argv[1],
    sys.argv[2],
    sys.argv[3] == "1",
    sys.argv[4] == "1",
)
manifest_url = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"

def fetch_json(url):
    with urllib.request.urlopen(url) as resp:
        return json.loads(resp.read().decode("utf-8"))

def sha1_file(path):
    h = hashlib.sha1()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()

print("[assets] Fetching official version manifest...")
manifest = fetch_json(manifest_url)
target_id = manifest["latest"]["release"] if version_req == "latest" else version_req
entry = next((v for v in manifest["versions"] if v["id"] == target_id), None)
if not entry:
    sys.exit(f"[assets] Version '{target_id}' not found in official manifest.")

print(f"[assets] Resolving version {target_id}...")
ver_meta = fetch_json(entry["url"])
client = ver_meta["downloads"]["client"]
jar_path = os.path.join(out_dir, "minecraft.jar")

if os.path.isfile(jar_path) and sha1_file(jar_path).lower() == client["sha1"].lower():
    print("[assets] minecraft.jar already up to date (SHA-1 verified).")
else:
    size_mb = client["size"] / (1024 * 1024)
    print(f"[assets] Downloading client JAR ({size_mb:.1f} MB) -> {jar_path}")
    tmp = jar_path + ".part"
    urllib.request.urlretrieve(client["url"], tmp)
    got = sha1_file(tmp).lower()
    if got != client["sha1"].lower():
        os.remove(tmp)
        sys.exit(f"[assets] SHA-1 mismatch: expected {client['sha1']}, got {got}")
    os.replace(tmp, jar_path)
    print(f"[assets] Verified minecraft.jar ({size_mb:.1f} MB).")

if include_server:
    server = ver_meta.get("downloads", {}).get("server")
    if server:
        srv_dir = os.path.join(out_dir, "server")
        os.makedirs(srv_dir, exist_ok=True)
        srv_path = os.path.join(srv_dir, "server.jar")
        if os.path.isfile(srv_path) and sha1_file(srv_path).lower() == server["sha1"].lower():
            print("[assets] server/server.jar already up to date (SHA-1 verified).")
        else:
            srv_mb = server["size"] / (1024 * 1024)
            print(f"[assets] Downloading Java server JAR ({srv_mb:.1f} MB) -> {srv_path}")
            tmp_srv = srv_path + ".part"
            urllib.request.urlretrieve(server["url"], tmp_srv)
            got_srv = sha1_file(tmp_srv).lower()
            if got_srv != server["sha1"].lower():
                os.remove(tmp_srv)
                sys.exit(f"[assets] SHA-1 mismatch for server.jar: expected {server['sha1']}, got {got_srv}")
            os.replace(tmp_srv, srv_path)
            print(f"[assets] Verified server/server.jar ({srv_mb:.1f} MB).")
else:
    print("[assets] Skipping server.jar (pass -IncludeServer -AcceptMinecraftEula to opt in).")

if with_audio:
    idx_info = ver_meta["assetIndex"]
    idx_dir = os.path.join(out_dir, "indexes")
    obj_dir = os.path.join(out_dir, "objects")
    os.makedirs(idx_dir, exist_ok=True)
    os.makedirs(obj_dir, exist_ok=True)

    idx_path = os.path.join(idx_dir, f"{idx_info['id']}.json")
    urllib.request.urlretrieve(idx_info["url"], idx_path)
    with open(idx_path, "r", encoding="utf-8") as f:
        objs = json.load(f)["objects"]

    audio = [(k, v["hash"], v["size"]) for k, v in objs.items() if k.startswith("minecraft/sounds/") and k.endswith(".ogg")]
    total = len(audio)
    cached = 0
    print(f"[assets] Syncing {total} vanilla OGG audio files...")
    for i, (_, h, sz) in enumerate(audio, 1):
        prefix = h[:2]
        sub = os.path.join(obj_dir, prefix)
        dest = os.path.join(sub, h)
        if os.path.isfile(dest) and os.path.getsize(dest) == sz:
            cached += 1
            continue
        os.makedirs(sub, exist_ok=True)
        urllib.request.urlretrieve(f"https://resources.download.minecraft.net/{prefix}/{h}", dest)
        if i % 25 == 0 or i == total:
            print(f"[assets] Audio progress: {i}/{total} (cached: {cached})")
    print(f"[assets] Audio sync complete ({total} files).")

print(f"[assets] Done! Local assets are ready in: {out_dir}")
PY
