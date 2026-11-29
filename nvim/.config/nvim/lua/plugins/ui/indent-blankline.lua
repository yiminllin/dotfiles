return {
	"lukas-reineke/indent-blankline.nvim",
	main = "ibl",
	config = function()
		require("ibl").setup({
			indent = { repeat_linebreak = true },
			scope = { show_start = false, show_end = false },
		})
	end,
}
