// rsa.GenerateKey(rand.Reader, 2048) in a comment, kept as a migration reminder.
package crypto

var note = "rsa.GenerateKey(rand.Reader, 2048)"

func makeKey() {
	rsa.GenerateKey(rand.Reader, 2048)
}

func logKey() {
	logger.Debug("rsa.GenerateKey(rand.Reader, 2048)")
}
