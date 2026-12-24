"""Validate the local RedStage team catalog without starting agents or contacting services."""
import argparse
import json
from pathlib import Path
import re

import yaml


TEAM = Path(__file__).resolve().parent
ROOT = TEAM.parent
SKILLS = TEAM / "skills"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def validate(config):
    require((ROOT / "AGENTS.md").is_file(), "AGENTS.md manquant à la racine")
    require((ROOT / "docs/ARCHITECTURE.md").is_file(), "docs/ARCHITECTURE.md manquant")
    require((ROOT / "docs/STORIES.md").is_file(), "docs/STORIES.md manquant")

    registry = json.loads((ROOT / ".agents/skills.json").read_text())
    require(
        any((ROOT / e["path"]).resolve() == SKILLS for e in registry["entries"]),
        "Registre .agents/skills.json incohérent",
    )
    require((ROOT / ".agents/skills").resolve() == SKILLS, "Lien .agents/skills incorrect")

    for path in [*config["rules"], *config["workflows"].values()]:
        require((ROOT / path).is_file(), f"Fichier absent: {path}")

    skills = set()
    for folder in SKILLS.iterdir():
        if not folder.is_dir():
            continue
        skill_file = folder / "SKILL.md"
        require(skill_file.is_file(), f"SKILL.md absent dans {folder}")
        source = skill_file.read_text()
        parts = re.split(r"^---[ \t]*$", source, maxsplit=2, flags=re.M)
        require(len(parts) == 3 and not parts[0] and parts[2].strip(), str(folder))
        metadata = yaml.safe_load(parts[1])
        require(metadata["name"] == folder.name, f"Nom incorrect dans {folder}")
        require(
            isinstance(metadata["description"], str) and metadata["description"].strip(),
            f"Description incorrecte dans {folder}",
        )
        skills.add(folder.name)

    for doc in [TEAM / "README.md", *SKILLS.glob("*/SKILL.md")]:
        for link in re.findall(r"\]\(([^)#\s]+)(?:#[^)]*)?\)", doc.read_text()):
            if ":" not in link:
                require((doc.parent / link).exists(), f"{doc} -> {link}")

    agents = {}
    assigned = set(config.get("optional_skills", {}))
    for agent in config["agents"]:
        key = agent["id"]
        require(key not in agents and agent["alias"] == "@" + key, key)
        profile = (ROOT / agent["file"]).read_text()
        names = set(agent["skills"])
        require(
            len(names) == len(agent["skills"]) and names <= skills,
            f"{key} doublon ou skill absent {names - skills}",
        )
        listed = set(re.findall(r"^- `([a-z0-9-]+)`", profile, re.M))
        require(names == listed, f"{key} fiche divergente {names ^ listed}")
        assigned.update(names)
        agents[key] = agent

    require(assigned == skills, f"Catalogue divergent (orphelins): {assigned ^ skills}")
    for route, (key, name) in config["routes"].items():
        require(key in agents and name in agents[key]["skills"], f"Route invalide {route}")

    print(
        f"OK — {len(agents)} rôles, {len(skills)} skills, {len(config['routes'])} routes et docs/STORIES.md validés."
    )
    return agents


if __name__ == "__main__":
    config = yaml.safe_load((TEAM / "team-config.yaml").read_text())
    parser = argparse.ArgumentParser()
    parser.add_argument("route", nargs="?", choices=config["routes"])
    args = parser.parse_args()
    agents = validate(config)
    if args.route:
        key, skill = config["routes"][args.route]
        print("@" + key, agents[key]["file"], f"agent-team/skills/{skill}/SKILL.md")
