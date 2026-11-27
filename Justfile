set positional-arguments

# Build and run aks, passing any arguments through: `just run -h`
run *args:
    @cargo run --quiet --bin aks -- "$@"
