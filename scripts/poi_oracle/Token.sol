// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

// Emits ERC-20 style Transfer events between 500 pseudo-random accounts.
contract Token {
    event Transfer(address indexed from, address indexed to, uint256 value);

    function batch(uint256 seed, uint256 n) external {
        for (uint256 i = 0; i < n; i++) {
            uint256 h = uint256(keccak256(abi.encode(seed, i)));
            address from = address(uint160(1 + (h % 500)));
            address to = address(uint160(1 + ((h >> 128) % 500)));
            emit Transfer(from, to, h % 1e18);
        }
    }
}
