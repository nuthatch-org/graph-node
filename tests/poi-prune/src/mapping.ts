import { BigInt, ethereum } from "@graphprotocol/graph-ts";
import { Counter } from "../generated/schema";

export function handleBlock(block: ethereum.Block): void {
  let counter = Counter.load("c");
  if (!counter) {
    counter = new Counter("c");
    counter.count = BigInt.zero();
  }
  counter.count = counter.count.plus(BigInt.fromI32(1));
  counter.lastBlock = block.number;
  counter.save();
}
