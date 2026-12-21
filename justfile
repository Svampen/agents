# Scan the full git history for leaked secrets (needs gitleaks installed; not part of check).
leaks:
    gitleaks git --log-opts=--all --config .gitleaks.toml --redact --no-banner .
