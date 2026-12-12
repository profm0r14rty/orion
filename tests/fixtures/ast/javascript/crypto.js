// crypto.generateKeyPairSync("rsa") in a comment, kept as a migration reminder.
const note = "crypto.generateKeyPairSync('rsa')";

function makeKey() {
  return crypto.generateKeyPairSync("rsa");
}

logger.debug("crypto.generateKeyPairSync('rsa')");
