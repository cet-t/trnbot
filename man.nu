def main [] {
  help main
}

def "main build" [--release] {
  if $release {
    (nix develop --command cargo build --release --workspace)
  } else {
    (nix develop --command cargo build --workspace)
  }
}

def "main run" [--release] {
  if $release {
    (nix develop --command cargo run --release)
  } else {
    (nix develop --command cargo run)
  }
}

