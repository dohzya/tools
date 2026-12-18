#!/bin/bash
set -e

echo "🚀 Setting up the dohzya/tools development environment..."

# Install mise if not already installed
if ! command -v mise &> /dev/null; then
    echo "📦 Installing mise..."
    curl https://mise.run | sh
    export PATH="$HOME/.local/bin:$PATH"
    echo "✅ mise installed"
else
    echo "✅ mise already installed"
fi

# Trust the repo's mise.toml first
echo "🔒 Trusting mise.toml..."
mise trust

# Install tools from mise.toml
echo "📦 Installing tools (Rust, Node, dprint, task...)..."
mise install

echo ""
echo "✨ Setup complete! You can now:"
echo "   - Run the Rust tests: task rust:test"
echo "   - Format code: task fmt"
echo "   - Run all checks: task validate"
