// KeyPairGenerator.getInstance("RSA") in a comment, kept as a migration reminder.

class Crypto {
    String note = "KeyPairGenerator.getInstance('RSA')";

    KeyPairGenerator makeKeyPair() {
        return KeyPairGenerator.getInstance("RSA");
    }

    void log() {
        logger.debug("KeyPairGenerator.getInstance('RSA')");
    }
}
