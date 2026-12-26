import { Address, BigInt, Bytes, ethereum } from "@graphprotocol/graph-ts";
import { Account, Stats, Transfer } from "./generated/schema";

// Declared here so the build does not need `graph codegen` for the ABI.
export class TransferEvent extends ethereum.Event {}

function account(address: Address): Account {
  let entity = Account.load(address);
  if (entity == null) {
    entity = new Account(address);
    entity.balance = BigInt.zero();
    entity.transferCount = 0;
  }
  return entity;
}

export function handleTransfer(event: TransferEvent): void {
  const from = event.parameters[0].value.toAddress();
  const to = event.parameters[1].value.toAddress();
  const value = event.parameters[2].value.toBigInt();

  const sender = account(from);
  sender.balance = sender.balance.minus(value);
  sender.transferCount += 1;
  sender.save();

  const receiver = account(to);
  receiver.balance = receiver.balance.plus(value);
  receiver.transferCount += 1;
  receiver.save();

  const id: Bytes = event.transaction.hash.concatI32(event.logIndex.toI32());
  const transfer = new Transfer(id);
  transfer.from = from;
  transfer.to = to;
  transfer.value = value;
  transfer.blockNumber = event.block.number;
  transfer.save();

  let stats = Stats.load("all");
  if (stats == null) {
    stats = new Stats("all");
    stats.transfers = 0;
    stats.volume = BigInt.zero();
  }
  stats.transfers += 1;
  stats.volume = stats.volume.plus(value);
  stats.save();
}
