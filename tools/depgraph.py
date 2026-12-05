#!/usr/bin/env python3
"""Combine the native and Web Cargo workspace crate graphs."""

import json
import re
import subprocess
from pathlib import Path


NODE = re.compile(r'^\s*(\d+)\s+\[\s*label\s*=\s*"((?:\\.|[^"])*)"(.*?)\]\s*$')
EDGE = re.compile(r'^\s*(\d+)\s*->\s*(\d+)\s+\[(.*?)\]\s*$')
ROOT = Path(__file__).resolve().parent.parent

# The graph keeps three architecture clusters. Each plugin and its private
# implementation crates collapse into one named node inside Plugins.
PLUGIN_GROUPS = {
    "terminal-plugin": ("Terminal", "terminal"),
    "browser-plugin": ("Browser", "browser", "browser-cef", "cef-host"),
    "graph-plugin": ("Graph", "graph"),
    "search-plugin": ("Search",),
    "canvas-plugin": ("Canvas", "canvas"),
    "radial-tree-plugin": ("Radial Tree", "radial-tree-explorer"),
    "pdf-plugin": ("PDF", "pdf", "pdf-view"),
    "media-plugin": ("Media", "media-view", "audio"),
}
CLUSTERS = [
    {
        "id": "shared", "title": "Shared", "layers": ("shared", "engines", "feature-ui"),
        "fill": "#dce9f7", "border": "#7896b7",
    },
    {
        "id": "contract", "title": "Plugin API", "layers": ("plugin-api",),
        "fill": "#eee3f5", "border": "#9575a8",
    },
    {
        "id": "plugins", "title": "Plugins", "packages": tuple(PLUGIN_GROUPS),
        "fill": "#e2f0df", "border": "#789b73",
    },
    {
        "id": "platform", "title": "Platform", "layers": ("application",),
        "fill": "#f8ead5", "border": "#b18a54",
        "children": [
            {"id": "platform_desktop", "title": "Desktop", "layers": ("host",), "fill": "#fcf2e4", "border": "#c5a575"},
            {"id": "platform_web", "title": "Web", "layers": ("apps",), "fill": "#fcf2e4", "border": "#c5a575"},
        ],
    },
]

COMMANDS = [
    [
        "cargo", "depgraph", "--all-deps", "--workspace-only",
        "--dedup-transitive-deps",
    ],
    [
        "cargo", "depgraph", "--manifest-path", "apps/web/Cargo.toml",
        "--root", "web", "--all-deps", "--dedup-transitive-deps",
        "--include",
        "web,drive-web,file-tree,document-ui,app,shared-ui,formats,commands,text,"
        "canvas-plugin,canvas,graph-plugin,graph,pdf-plugin,pdf-view,pdf,"
        "plugin-api,cache,markdown,search,radial-tree-plugin,radial-tree-explorer",
    ],
]


def read_graph(command):
    result = subprocess.run(command, check=True, capture_output=True, text=True)
    ids = {}
    nodes = {}
    edges = []
    for line in result.stdout.splitlines():
        if match := NODE.match(line):
            old_id, label, attrs = match.groups()
            ids[old_id] = label
            nodes.setdefault(label, attrs.strip())
        elif match := EDGE.match(line):
            source, target, attrs = match.groups()
            edges.append((ids[source], ids[target], attrs.strip()))
    return nodes, edges


def main():
    layer_config = json.loads((ROOT / "layers.json").read_text())
    package_clusters = {}

    def assign_packages(cluster):
        for layer in cluster.get("layers", ()):
            for package in layer_config["layers"][layer]:
                package_clusters[package] = cluster["id"]
        for package in cluster.get("packages", ()):
            package_clusters[package] = cluster["id"]
        for child in cluster.get("children", ()):
            assign_packages(child)

    for cluster in CLUSTERS:
        assign_packages(cluster)

    nodes = {}
    edges = {}
    for command in COMMANDS:
        graph_nodes, graph_edges = read_graph(command)
        nodes.update({key: nodes.get(key, value) for key, value in graph_nodes.items()})
        for source, target, attrs in graph_edges:
            edges.setdefault((source, target), attrs)

    plugin_members = {
        package: representative
        for representative, (_, *members) in PLUGIN_GROUPS.items()
        for package in (representative, *members)
    }
    plugin_labels = {package: label for package, (label, *_) in PLUGIN_GROUPS.items()}
    folded_nodes = {}
    for package, attrs in nodes.items():
        representative = plugin_members.get(package, package)
        if representative not in folded_nodes or package == representative:
            folded_nodes[representative] = attrs
    folded_edges = {}
    for (source, target), attrs in edges.items():
        source = plugin_members.get(source, source)
        target = plugin_members.get(target, target)
        if source != target:
            folded_edges.setdefault((source, target), attrs)
    nodes, edges = folded_nodes, folded_edges

    print('digraph {')
    print('    graph [rankdir=LR, labelloc=t, compound=true, label="Desktop + Web crate dependencies"];')
    print('    node [fontname="Helvetica", fontsize=10];')
    ids = {label: f'n{index}' for index, label in enumerate(nodes)}
    ungrouped = []
    for label in nodes:
        if label not in package_clusters:
            ungrouped.append(label)

    def emit_node(label):
        attrs = nodes[label]
        if label in {"desktop", "web"}:
            attrs = f'{attrs} shape=doubleoctagon penwidth=2'.strip()
        cluster = next((cluster for cluster in all_clusters if cluster["id"] == package_clusters.get(label)), None)
        if cluster:
            fill, border = cluster.get("fill", "#edf5eb"), cluster.get("border", "#789b73")
            attrs = f'{attrs} style=filled fillcolor="{fill}" color="{border}"'.strip()
        else:
            attrs = f'{attrs} style=filled fillcolor="#eeeeee" color="#aaaaaa"'.strip()
        shown_label = plugin_labels.get(label, label)
        print(f'        {ids[label]} [label="{shown_label}" {attrs}];')

    all_clusters = []

    def collect(cluster):
        all_clusters.append(cluster)
        for child in cluster.get("children", ()):
            collect(child)

    for cluster in CLUSTERS:
        collect(cluster)

    def emit_cluster(cluster, indent="    "):
        fill, border = cluster.get("fill", "#edf5eb"), cluster.get("border", "#789b73")
        print(f'{indent}subgraph cluster_{cluster["id"]} {{')
        print(f'{indent}    label="{cluster["title"]}"; style="rounded,filled"; fillcolor="{fill}"; color="{border}";')
        for label in nodes:
            if package_clusters.get(label) == cluster["id"]:
                emit_node(label)
        for child in cluster.get("children", ()):
            emit_cluster(child, indent + "    ")
        print(f'{indent}}}')

    for cluster in CLUSTERS:
        emit_cluster(cluster)
    for label in ungrouped:
        emit_node(label)

    for (source, target), attrs in edges.items():
        print(f'    {ids[source]} -> {ids[target]} [{attrs}];')
    print('}')


if __name__ == "__main__":
    main()
