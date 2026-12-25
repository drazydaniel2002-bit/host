"""La ficha del motor publicado (motor.json): ficha.py <carpeta> <Cargo.toml del motor> <commit>"""
import hashlib
import json
import re
import sys
from pathlib import Path

carpeta, cargo, commit = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
# La versión es <la suya>+<Minecraft Java>-<Bedrock>
version = re.search(r'^version = "(.+?)"', cargo.read_text(encoding="utf-8"), re.M)[1]
minecraft = re.search(r"\+([\d.]+)-", version)[1]
archivos = {
    a.name: {"sha256": hashlib.sha256(a.read_bytes()).hexdigest(), "bytes": a.stat().st_size}
    for a in sorted(carpeta.iterdir())
}
print(json.dumps({"version": f"{version}-{commit[:9]}", "minecraft": minecraft, "configuracion": "core.toml", "archivos": archivos}, indent=2))
