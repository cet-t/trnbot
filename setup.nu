const SRC_DIR = "./target/release"
const DST_DIR = "./bin"

def main [--run(-r), --mv, --fs] {
  (nu man.nu build --release)

  if $env.LAST_EXIT_CODE != 0 {
    return
  }

  if $mv {
    (cp -f $"($SRC_DIR)/trnbot" $"($DST_DIR)/trnbot.new")
    (mv -f $"($DST_DIR)/trnbot.new" $"($DST_DIR)/trnbot")
  }

  if $env.LAST_EXIT_CODE != 0 {
    return
  }

  if $fs and $mv {
    (cp -f $"($SRC_DIR)/fileserver" $"($DST_DIR)/fileserver.new")
    (mv -f $"($DST_DIR)/fileserver.new" $"($DST_DIR)/fileserver")
  }

  if $env.LAST_EXIT_CODE != 0 {
    return
  }

  if $run {
    (job spawn {|| ^$"($DST_DIR)/trnbot"})

    if $fs {
      (job spawn {|| ^$"($DST_DIR)/fileserver"})
    }
  }
}
