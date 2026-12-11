-- You must enable the exrc setting in neovim for this config file to be used.
local rust_analyzer = {
    cargo = {
        target = "xtensa-esp32-none-elf",
        allTargets = false,
        extraEnv = { RUSTUP_TOOLCHAIN = "esp" },
    },
}

-- Note the neovim name of the language server is rust_analyzer with an underscore.
vim.lsp.config("rust_analyzer", {
	cmd = { "rustup", "run", "stable", "rust-analyzer" },
    settings = {
        ["rust-analyzer"] = rust_analyzer,
    },
})
