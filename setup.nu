def main [--run(-r)] {
  (nu ./run.nu build --release)

  if $env.LAST_EXIT_CODE != 0 {
    return
  }

  (cp -f ./target/release/trnbot ./bin/trnbot.new)
  (mv -f ./bin/trnbot.new ./bin/trnbot)

  if $env.LAST_EXIT_CODE != 0 {
    return
  }

  (cp -f ./target/release/fileserver ./bin/fileserver.new)
  (mv -f ./bin/fileserver.new ./bin/fileserver)

  if $env.LAST_EXIT_CODE != 0 {
    return
  }

  if $run {
    ^$"./bin/trnbot"
  }
}
