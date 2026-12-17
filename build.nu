def main [] {
  let _ = (cargo build --release);

  if $env.LAST_EXIT_CODE != 0 {
    return;
  }

  (cp -f ./target/release/trnbot ./bin/trnbot)
}
