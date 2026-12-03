loc:
    find . -name "*.rs" -not -path "*/target/*" | xargs wc -l | sort -nr | awk '/ total$/ { total = $0; next } { print } END { if (total) print total }'
