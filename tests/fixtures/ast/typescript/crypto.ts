// crypto.generateKeyPairSync("rsa") in a comment, kept as a migration reminder.
const note: string = "crypto.generateKeyPairSync('rsa')";

function makeKey(): unknown {
  return crypto.generateKeyPairSync("rsa");
}

logger.debug("crypto.generateKeyPairSync('rsa')");
