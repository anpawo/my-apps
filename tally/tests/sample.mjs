// Invented payments and settings, for the tests and the README's picture.
const card = (date, amount, category, shop) => `${date},${amount},"${category}",${shop},FACTURE CARTE DU 010126 ${shop.toUpperCase()} CARTE 0000,1,1`;
const food = 'Restaurants, fast food & coffee';
export const payments = ['date,amount,category,merchant,wording,bank_category,bank_subcategory',
  ...['10', '11', '12'].flatMap(m => [
    card(`2026-${m}-03`, '-12.99', 'Subscriptions & apps', 'Musicbox'),
    card(`2026-${m}-05`, '-35.00', 'Leisure & sport', 'City Gym'),
    `2026-${m}-10,-420.00,Loan repayment,ECHEANCE PRET ${m},ECHEANCE PRET ${m},4,3`,
    card(`2026-${m}-12`, '-18.40', food, 'Noodle Bar'),
    card(`2026-${m}-19`, '-24.10', food, 'Noodle Bar')]),
  card('2026-12-15', '-90.00', 'Subscriptions & apps', 'Codehelper'),
  card('2026-12-16', '-64.35', 'Groceries & bakeries', 'Corner Market'),
  card('2026-12-18', '-79.00', 'Clothes', 'Blue Thread'),
  '2026-12-29,-9.99,Other,FACTURE CARTE DU 281226 PIXE,FACTURE CARTE DU 281226 PIXEL*GAMES CARTE 0000,1,1',
  '2026-12-02,1400.00,Salary,Acme,VIR SEPA RECU /DE ACME /MOTIF SALAIRE NOV 26 /REF,1,1',
  '2026-12-30,2050.00,Salary,Acme,VIR SEPA RECU /DE ACME /MOTIF SALAIRE DEC 26 /REF,1,1',
  '2026-12-24,50.00,Other income,Grandma,VIR SEPA RECU /DE GRANDMA /MOTIF XMAS /REF,1,1',
  '2026-12-20,-300.00,Transfers to people,VIREMENT SEPA EMIS /MOTIF FUND,VIREMENT SEPA EMIS /MOTIF FUND /BEN MY BROKER /REF,1,1',
  '2026-12-21,-200.00,Own savings,Savings,VIR CPTE A CPTE EMIS,1,1', ''].join('\n');
export const settings = {
  monthly: [{ match: 'echeance pret', name: 'Loan' }, { match: 'codehelper', name: 'Codehelper', back: 'Acme' }],
  invested: ['my broker'],
  pay: { usual: { bonus: 300, expenses: 90 }, months: { '2026-12': { bonus: 400, expenses: 90 } } },
};
