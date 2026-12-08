// RSA_generate_key_ex(rsa, 2048, e, NULL) in a comment, kept as a migration reminder.
#include <openssl/rsa.h>

static const char *note = "RSA_generate_key_ex(rsa, 2048, e, NULL)";

static void make_key(RSA *rsa, BIGNUM *e) {
    RSA_generate_key_ex(rsa, 2048, e, NULL);
}

static void log_key(void) {
    std::printf("%s\n", R"(RSA_generate_key_ex(rsa, 2048, e, NULL))");
}
