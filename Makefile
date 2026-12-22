# Commands: make test (checks and unit tests), make e2e (end to end), make operator-test (setup/update/rollback in Docker), make image (both platforms, no push).
.PHONY: test e2e image frontend

frontend:
	cd frontend && npm ci --no-audit --no-fund && npm run check && npm run build

test: frontend
	cargo fmt --check
	cargo clippy --all-targets --features e2e -- -D warnings
	cargo test

e2e:
	scripts/e2e.sh
operator-test:
	scripts/operator-test.sh

image:
	docker buildx build --platform linux/amd64,linux/arm64 .
