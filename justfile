loc:
    tokei --types Rust
loc1:
    tokei --types Rust --files | grep '\.rs\s' | sort -k3 -nr | head -n 30

depgraph:
    python3 tools/depgraph.py | dot -Tsvg -o docs/dependency-graph.svg
