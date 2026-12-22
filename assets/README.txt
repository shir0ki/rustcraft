# Portable Assets Directory (Textures, Sounds & Music)

This repository does NOT redistribute any Mojang copyrighted assets.
To supply your own legally owned Minecraft: Java Edition assets at runtime,
choose any of the following options:

1. Automatic local detection (default):
   RustCraft automatically scans your local `.minecraft` / PrismLauncher
   installation, or reads `RUSTCRAFT_MC_JAR` / `RUSTCRAFT_MC_ASSETS`.

2. Extract from your existing local `.minecraft` into this folder:
       rc-app --extract-assets assets

3. Fetch directly from Mojang's official version manifest (SHA-1 verified):
   Windows (PowerShell):
       .\scripts\fetch-assets.ps1
       .\scripts\fetch-assets.ps1 -WithAudio
   Linux / macOS:
       ./scripts/fetch-assets.sh
       ./scripts/fetch-assets.sh latest --audio

Downloaded files (`assets/minecraft.jar`, `assets/sounds/`, `assets/indexes/`,
`assets/objects/`) are ignored by `.gitignore` and will never be committed.
