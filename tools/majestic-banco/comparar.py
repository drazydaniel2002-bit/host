#!/usr/bin/env python3
"""Compara motores alternándolos en el mismo PC y enseña la mediana de cada medida.

comparar.py <majestic-banco> [--escenas explorar,criaturas] [--segundos 15] [--vueltas 3] nombre=ruta[,VAR=valor…] …

El primero es la referencia. Alternarlos reparte lo que cambia solo en el PC (temperatura, otros programas); aun así,
una diferencia menor que la que hay entre vueltas del mismo motor (la columna ±) no dice nada."""
import argparse
import json
import statistics
import subprocess
import sys

p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
p.add_argument("banco")
p.add_argument("--escenas", default="explorar,criaturas")
p.add_argument("--segundos", type=int, default=15)
p.add_argument("--vueltas", type=int, default=3)
p.add_argument("--jugadores", type=int, default=6)
p.add_argument("motores", nargs="+")
a = p.parse_args()

motores = {}
for m in a.motores:
    nombre, resto = m.split("=", 1)
    ruta, *entorno = resto.split(",")
    motores[nombre] = (ruta, entorno)
medidas = {n: {} for n in motores}
for vuelta in range(a.vueltas):
    for nombre, (ruta, entorno) in motores.items():
        orden = [a.banco, "--motor", ruta, "--escenas", a.escenas, "--segundos", str(a.segundos)]
        orden += ["--jugadores", str(a.jugadores)]
        for e in entorno:
            orden += ["--entorno", e]
        r = subprocess.run(orden, capture_output=True, text=True)
        if r.returncode:
            sys.exit(f"{nombre}: {r.stdout[-2000:]}{r.stderr[-2000:]}")
        for escena, datos in json.loads(r.stdout.strip().splitlines()[-1]).items():
            for clave, valor in datos.items():
                medidas[nombre].setdefault((escena, clave), []).append(float(valor))
        print(f"vuelta {vuelta + 1}/{a.vueltas}: {nombre}", file=sys.stderr)

base = next(iter(motores))
print("| medida | " + " | ".join(motores) + " |\n|---|" + "---|" * len(motores))
for clave in medidas[base]:
    referencia = statistics.median(medidas[base][clave])
    celdas = []
    for nombre in motores:
        v = medidas[nombre].get(clave, [])
        if not v:
            celdas.append("")
            continue
        m = statistics.median(v)
        celda = f"{m:g} ±{(max(v) - min(v)) / 2:.2g}"
        if nombre != base and referencia:
            celda += f" ({(m / referencia - 1) * 100:+.0f} %)"
        celdas.append(celda)
    print(f"| {clave[0]} {clave[1]} | " + " | ".join(celdas) + " |")
